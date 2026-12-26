//! hc's side of a connection, with the flow rules of its own source: 256 KiB of credit, turns
//! of 16 KiB between streams, and a new picture for a viewer more than 4 MiB behind.

use std::collections::{BTreeMap, VecDeque};

use serde_json::{Value, json};
use warsha_session::hc::wire::{Body, Frame, RPC, Reader};

pub const WINDOW: usize = 256 * 1024;
const MAX_PENDING: usize = 4 << 20;
const CHUNK: usize = 16 * 1024;

#[derive(Default)]
pub struct Stream {
    pending: VecDeque<u8>,
    credit: usize,
}

pub struct FakeHc {
    pub version: &'static str,
    pub generation: u64,
    pub features: Vec<&'static str>,
    /// Everything the client sent after `hello`, except credit.
    pub received: Vec<Frame>,
    pub repaints: usize,
    pub reader: Reader,
    pub greeted: bool,
    pub control: VecDeque<Vec<u8>>,
    pub streams: BTreeMap<u32, Stream>,
    pub turn: u32,
}

impl Default for FakeHc {
    fn default() -> Self {
        Self {
            version: "0.1.23",
            generation: 1,
            features: vec!["framed", "attach", "events", "automatic_input"],
            received: Vec::new(),
            repaints: 0,
            reader: Reader::default(),
            greeted: false,
            control: VecDeque::new(),
            streams: BTreeMap::new(),
            turn: 0,
        }
    }
}

impl FakeHc {
    pub fn receive(&mut self, bytes: &[u8]) {
        self.reader.push(bytes);
        if !self.greeted {
            let Some(line) = self.reader.line().expect("a line") else {
                return;
            };
            let hello: Value = serde_json::from_slice(&line).expect("JSON");
            assert_eq!(
                (&hello["method"], &hello["params"]["framed"]),
                (&json!("hello"), &json!(true))
            );
            self.greeted = true;
            let result = json!({
                "generation": self.generation, "version": self.version, "framed": true,
                "core": {}, "methods": [], "features": self.features,
            });
            let answer = json!({ "jsonrpc": "2.0", "id": hello["id"], "result": result });
            self.control.push_back(format!("{answer}\n").into_bytes());
        }
        while let Some(frame) = self.reader.frame().expect("a valid frame") {
            self.frame(frame);
        }
    }

    fn frame(&mut self, frame: Frame) {
        match &frame.body {
            Body::Credit(bytes) => {
                if let Some(stream) = self.streams.get_mut(&frame.channel) {
                    stream.credit += *bytes as usize;
                }
                return;
            }
            Body::Data(message) if frame.channel == RPC => {
                let request: Value = serde_json::from_slice(message).expect("JSON");
                self.call(&request);
            }
            Body::Close(_) => self.close(frame.channel, ""),
            _ => {}
        }
        self.received.push(frame);
    }

    fn call(&mut self, request: &Value) {
        let mut answer = json!({ "jsonrpc": "2.0", "id": request["id"] });
        match request["method"].as_str().expect("a method") {
            "terminal.attach" if request["params"]["terminal"] == "t999" => {
                let data = json!({ "kind": "not_found", "hint": "hc ls" });
                answer["error"] =
                    json!({ "code": -32000, "message": "no terminal t999", "data": data });
            }
            "terminal.attach" | "events.subscribe" => {
                let channel = self.streams.keys().last().map_or(1, |c| c + 1);
                let stream = Stream {
                    credit: WINDOW,
                    ..Stream::default()
                };
                self.streams.insert(channel, stream);
                let automatic = self.features.contains(&"automatic_input");
                answer["result"] = json!({ "channel": channel, "automatic_input": automatic });
            }
            _ => answer["result"] = json!({}),
        }
        self.control(RPC, Body::Data(answer.to_string().into_bytes()));
    }

    pub fn control(&mut self, channel: u32, body: Body) {
        let mut bytes = Vec::new();
        Frame::new(channel, body)
            .write(&mut bytes)
            .expect("a short frame");
        self.control.push_back(bytes);
    }

    /// The program writes something.
    pub fn output(&mut self, channel: u32, bytes: &[u8]) {
        let Some(stream) = self.streams.get_mut(&channel) else {
            return;
        };
        if stream.pending.len() + bytes.len() > MAX_PENDING {
            stream.pending.clear();
            stream.pending.extend(b"\x18[new picture]");
            self.repaints += 1;
        } else {
            stream.pending.extend(bytes);
        }
    }

    pub fn close(&mut self, channel: u32, reason: &str) {
        self.streams.remove(&channel);
        self.control(channel, Body::Close(reason.into()));
    }

    /// The next bytes on the wire: answers first, then one piece of each stream in turn.
    pub fn next(&mut self) -> Option<Vec<u8>> {
        if let Some(bytes) = self.control.pop_front() {
            return Some(bytes);
        }
        let ready = |(_, s): &(&u32, &Stream)| s.credit > 0 && !s.pending.is_empty();
        let channels: Vec<u32> = self.streams.iter().filter(ready).map(|(c, _)| *c).collect();
        self.turn = *channels
            .iter()
            .find(|c| **c > self.turn)
            .or(channels.first())?;
        let stream = self.streams.get_mut(&self.turn)?;
        let length = stream.pending.len().min(stream.credit).min(CHUNK);
        stream.credit -= length;
        let piece = stream.pending.drain(..length).collect();
        let mut bytes = Vec::new();
        Frame::new(self.turn, Body::Data(piece))
            .write(&mut bytes)
            .expect("a short frame");
        Some(bytes)
    }
}
