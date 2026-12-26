//! Our side of a connection to hc, as bytes only: the caller moves them between [`Client`] and
//! `hc connect`, a pipe or a socket.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::wire::{Body, Frame, RPC, Reader, WireError};

/// The protocol generation we speak.
pub const GENERATION: u64 = 1;
/// The oldest hc this was tested with.
pub const OLDEST: [u64; 3] = [0, 1, 23];

/// How many bytes of a stream hc sends before we confirm any.
const WINDOW: usize = 256 * 1024;
/// Confirm in steps, so that a slow trickle of output does not cost a frame each time.
const CONFIRM: usize = WINDOW / 4;
/// Input goes out in pieces, so that nothing else waits behind a big paste.
const PIECE: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct CallId(u64);

/// One attached terminal, or the events.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct StreamId(u32);

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// hc answered, and calls can be made.
    Ready { version: String },
    /// The answer to a call. `stream` is what the call opened, if anything.
    Answer {
        call: CallId,
        result: Result<Value, CallError>,
        stream: Option<StreamId>,
    },
    /// Output of a stream. Call [`Client::consumed`] once it is handled: hc stops sending when
    /// 256 KiB wait, and a terminal that falls far behind gets a new picture of its screen.
    Output(StreamId, Vec<u8>),
    /// The grid has this size for the output that follows. `leads` tells whether our size counts.
    Size {
        stream: StreamId,
        cols: u16,
        rows: u16,
        leads: bool,
    },
    /// The stream is over. The reason is JSON from hc, such as `{"reason":"exited",...}`, or
    /// null after [`Client::close`].
    Closed(StreamId, Value),
}

/// A call that hc refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallError {
    /// A stable word such as `not_found`, for decisions. Empty when hc gives none.
    pub kind: String,
    pub message: String,
    pub hint: Option<String>,
}

/// The connection cannot be used any more. Close it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClientError {
    Wire(WireError),
    /// Something else than hc answered, or hc broke its protocol.
    Unexpected(&'static str),
    /// hc speaks another protocol generation.
    Generation(u64),
    /// hc is older than [`OLDEST`].
    TooOld {
        version: String,
    },
}

impl From<WireError> for ClientError {
    fn from(error: WireError) -> Self {
        Self::Wire(error)
    }
}

impl std::fmt::Display for ClientError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Wire(error) => error.fmt(f),
            Self::Unexpected(what) => write!(f, "unexpected answer from hc: {what}"),
            Self::Generation(theirs) => {
                write!(
                    f,
                    "hc speaks protocol {theirs}, and this version needs {GENERATION}"
                )
            }
            Self::TooOld { version } => {
                let [a, b, c] = OLDEST;
                write!(
                    f,
                    "hc {version} is too old, and this version needs {a}.{b}.{c}"
                )
            }
        }
    }
}

impl std::error::Error for ClientError {}

/// How a terminal is attached.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attach {
    /// `t7`, or `machine/t7`.
    pub terminal: String,
    pub cols: u16,
    pub rows: u16,
    /// Lines of history to send before the screen.
    pub history: u32,
    /// Back after a lost connection: do not take the size over from another viewer.
    pub resumed: bool,
}

#[derive(Debug)]
struct Stream {
    /// What hc may still send.
    credit: usize,
    /// Handled, and not confirmed yet.
    consumed: usize,
    /// Given out, and not handled yet.
    waiting: usize,
    automatic_input: bool,
    /// We closed it, and wait for the answer.
    closing: bool,
}

#[derive(Debug)]
pub struct Client {
    reader: Reader,
    outgoing: Vec<u8>,
    /// Empty until hc answered `hello`.
    features: Option<Vec<String>>,
    last_call: u64,
    /// Calls without an answer, and whether they open a stream.
    calls: BTreeMap<CallId, bool>,
    streams: BTreeMap<StreamId, Stream>,
}

impl Default for Client {
    fn default() -> Self {
        let hello = json!({
            "jsonrpc": "2.0", "id": 0, "method": "hello",
            "params": { "framed": true, "generation": GENERATION },
        });
        Self {
            reader: Reader::default(),
            outgoing: format!("{hello}\n").into_bytes(),
            features: None,
            last_call: 0,
            calls: BTreeMap::new(),
            streams: BTreeMap::new(),
        }
    }
}

impl Client {
    /// The bytes to send to hc now. Ask after every other call.
    pub fn outgoing(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.outgoing)
    }

    /// Takes bytes that hc sent, cut anywhere.
    pub fn receive(
        &mut self,
        bytes: &[u8],
        mut emit: impl FnMut(Event),
    ) -> Result<(), ClientError> {
        self.reader.push(bytes);
        if self.features.is_none() {
            let Some(line) = self.reader.line()? else {
                return Ok(());
            };
            emit(self.hello(&line)?);
        }
        while let Some(frame) = self.reader.frame()? {
            if let Some(event) = self.frame(frame)? {
                emit(event);
            }
        }
        Ok(())
    }

    fn hello(&mut self, line: &[u8]) -> Result<Event, ClientError> {
        let unexpected = ClientError::Unexpected;
        let answer: Value =
            serde_json::from_slice(line).map_err(|_| unexpected("this is not hc"))?;
        if answer["error"]["data"]["kind"] == "unsupported_generation" {
            return Err(unexpected("hc does not support our protocol generation"));
        }
        let hello = &answer["result"];
        let generation = hello["generation"]
            .as_u64()
            .ok_or(unexpected("no generation"))?;
        if generation != GENERATION {
            return Err(ClientError::Generation(generation));
        }
        let version = hello["version"]
            .as_str()
            .ok_or(unexpected("no version"))?
            .to_owned();
        if number(&version).is_none_or(|n| n < OLDEST) {
            return Err(ClientError::TooOld { version });
        }
        if hello["framed"] != true {
            return Err(unexpected("no framed mode"));
        }
        let features = hello["features"].as_array().into_iter().flatten();
        self.features = Some(
            features
                .filter_map(|f| f.as_str().map(str::to_owned))
                .collect(),
        );
        if !["attach", "events"]
            .iter()
            .all(|needed| self.supports(needed))
        {
            return Err(unexpected("no terminals or events"));
        }
        Ok(Event::Ready { version })
    }

    /// Whether hc announced this feature. Nothing is supported before [`Event::Ready`].
    pub fn supports(&self, feature: &str) -> bool {
        self.features.iter().flatten().any(|f| f == feature)
    }

    /// Calls a method of hc's API. Not for the two methods that open a stream, which have their
    /// own functions. Only after [`Event::Ready`].
    pub fn call(&mut self, method: &str, params: Value) -> CallId {
        self.request(method, params, false)
    }

    pub fn attach(&mut self, attach: &Attach) -> CallId {
        let Attach {
            terminal,
            cols,
            rows,
            history,
            resumed,
        } = attach;
        let mut params = json!({
            "terminal": terminal, "cols": cols, "rows": rows, "history": history,
            "resumed": resumed,
        });
        if self.supports("size_control") {
            params["size_control"] = true.into();
        }
        self.request("terminal.attach", params, true)
    }

    /// Asks for all changes. The answer has the list of terminals now, and the stream gives
    /// one JSON message on each line.
    pub fn subscribe(&mut self) -> CallId {
        self.request("events.subscribe", json!({}), true)
    }

    fn request(&mut self, method: &str, params: Value, opens: bool) -> CallId {
        debug_assert!(self.features.is_some(), "a call before hc is ready");
        self.last_call += 1;
        let id = CallId(self.last_call);
        self.calls.insert(id, opens);
        let message = json!({ "jsonrpc": "2.0", "id": id.0, "method": method, "params": params });
        self.send(RPC, Body::Data(message.to_string().into_bytes()));
        id
    }

    fn send(&mut self, channel: u32, body: Body) {
        // Only a call of more than 16 MiB is refused. It then stays without an answer.
        let sent = Frame::new(channel, body).write(&mut self.outgoing);
        debug_assert!(sent.is_ok(), "a call that is too long");
    }

    fn frame(&mut self, frame: Frame) -> Result<Option<Event>, ClientError> {
        if frame.channel == RPC {
            let Body::Data(message) = frame.body else {
                return Ok(None);
            };
            return self.answer(&message);
        }
        let id = StreamId(frame.channel);
        let Some(stream) = self.streams.get_mut(&id) else {
            return Ok(None);
        };
        Ok(match frame.body {
            Body::Data(bytes) => {
                let Some(credit) = stream.credit.checked_sub(bytes.len()) else {
                    return Err(ClientError::Unexpected("more output than we allowed"));
                };
                stream.credit = credit;
                if stream.closing {
                    return Ok(None);
                }
                stream.waiting += bytes.len();
                Some(Event::Output(id, bytes))
            }
            Body::SizeControl { cols, rows, leads } if !stream.closing => Some(Event::Size {
                stream: id,
                cols,
                rows,
                leads,
            }),
            Body::Close(reason) => {
                self.streams.remove(&id);
                Some(Event::Closed(
                    id,
                    serde_json::from_slice(&reason).unwrap_or(Value::Null),
                ))
            }
            _ => None,
        })
    }

    fn answer(&mut self, message: &[u8]) -> Result<Option<Event>, ClientError> {
        let Ok(mut message) = serde_json::from_slice::<Value>(message) else {
            return Err(ClientError::Unexpected("a message that is no JSON"));
        };
        let Some(call) = message["id"].as_u64().map(CallId) else {
            return Ok(None);
        };
        let Some(opens) = self.calls.remove(&call) else {
            return Ok(None);
        };
        if let Some(error) = message.get("error") {
            let text = |value: &Value| value.as_str().map(str::to_owned);
            let error = CallError {
                kind: text(&error["data"]["kind"]).unwrap_or_default(),
                message: text(&error["message"]).unwrap_or_default(),
                hint: text(&error["data"]["hint"]),
            };
            return Ok(Some(Event::Answer {
                call,
                result: Err(error),
                stream: None,
            }));
        }
        let result = message["result"].take();
        let mut stream = None;
        if opens {
            let channel = result["channel"]
                .as_u64()
                .and_then(|c| u32::try_from(c).ok());
            let Some(channel) = channel.filter(|c| *c != RPC) else {
                return Err(ClientError::Unexpected("a stream without a channel"));
            };
            let new = Stream {
                credit: WINDOW,
                consumed: 0,
                waiting: 0,
                automatic_input: result["automatic_input"] == true
                    && self.supports("automatic_input"),
                closing: false,
            };
            if self.streams.insert(StreamId(channel), new).is_some() {
                return Err(ClientError::Unexpected("a channel that is already open"));
            }
            stream = Some(StreamId(channel));
        }
        Ok(Some(Event::Answer {
            call,
            result: Ok(result),
            stream,
        }))
    }

    /// Tells that so many bytes of [`Event::Output`] were handled, so hc may send more. A
    /// terminal that nobody sees can wait with this: hc then keeps its output, or a new picture
    /// of its screen, and other streams are not slowed down.
    pub fn consumed(&mut self, id: StreamId, bytes: usize) {
        let Some(stream) = self.streams.get_mut(&id) else {
            return;
        };
        // Never more than was received: hc would send without a limit.
        let bytes = bytes.min(stream.waiting);
        stream.waiting -= bytes;
        stream.consumed += bytes;
        if stream.consumed >= CONFIRM && !stream.closing {
            let credit = std::mem::take(&mut stream.consumed);
            stream.credit += credit;
            self.send(id.0, Body::Credit(credit as u32));
        }
    }

    /// Sends what the user typed or pasted. It makes our size count.
    pub fn input(&mut self, id: StreamId, bytes: &[u8]) {
        if self.is_open(id) {
            for piece in bytes.chunks(PIECE) {
                self.send(id.0, Body::Data(piece.to_vec()));
            }
        }
    }

    /// Sends what the terminal answers by itself, such as its cursor position.
    pub fn automatic_input(&mut self, id: StreamId, bytes: &[u8]) {
        if !self.streams.get(&id).is_some_and(|s| s.automatic_input) {
            // hc would ignore the other kind, and the program would wait for its answer.
            return self.input(id, bytes);
        }
        if self.is_open(id) {
            for piece in bytes.chunks(PIECE) {
                self.send(id.0, Body::AutomaticInput(piece.to_vec()));
            }
        }
    }

    pub fn resize(&mut self, id: StreamId, cols: u16, rows: u16) {
        if self.is_open(id) {
            self.send(id.0, Body::Resize { cols, rows });
        }
    }

    pub fn focus(&mut self, id: StreamId, focused: bool) {
        if self.is_open(id) {
            self.send(id.0, Body::Focus(focused));
        }
    }

    /// Stops a stream. The program keeps running. [`Event::Closed`] follows, without output
    /// before it.
    pub fn close(&mut self, id: StreamId) {
        if self.is_open(id) {
            self.send(id.0, Body::Close(Vec::new()));
        }
        if let Some(stream) = self.streams.get_mut(&id) {
            stream.closing = true;
        }
    }

    fn is_open(&self, id: StreamId) -> bool {
        self.streams.get(&id).is_some_and(|s| !s.closing)
    }
}

/// The numbers of a version such as `0.1.23` or `0.2.0-beta`.
fn number(version: &str) -> Option<[u64; 3]> {
    let mut parts = version
        .split(['-', '+'])
        .next()?
        .split('.')
        .map(|part| part.parse().ok());
    let number = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(number)
}
