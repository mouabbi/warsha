//! Our side of a connection to hc, as bytes only: the caller moves them between [`Client`] and
//! `hc connect`, a pipe or a socket.

use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};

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
/// Input goes out in pieces, so that other terminals do not wait behind a big paste.
const PIECE: usize = 64 * 1024;
/// How much a login shell may print before hc answers.
const BANNER: usize = 64 * 1024;
/// How many braces of one line are tried as the start of its answer.
const BRACES: usize = 64;

/// Counts the connections of this process.
static CONNECTIONS: AtomicU64 = AtomicU64::new(0);

/// Names one call, also among several connections.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct CallId {
    connection: u64,
    number: u64,
}

/// One attached terminal, or the events. hc counts its channels from 1 on every connection. The
/// connection is part of the name, so that input for an old one cannot reach another terminal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct StreamId {
    connection: u64,
    channel: u32,
}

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
    /// hc refused the connection.
    Refused(CallError),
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
            Self::Refused(error) => write!(f, "hc refused the connection: {}", error.message),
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
    size_control: bool,
    /// We closed it, and wait for the answer.
    closing: bool,
}

#[derive(Debug)]
pub struct Client {
    connection: u64,
    reader: Reader,
    /// Lines before the answer to `hello`, in bytes.
    skipped: usize,
    /// Empty until hc answered `hello`.
    features: Option<Vec<String>>,
    last_call: u64,
    /// Calls without an answer, and whether they open a stream.
    calls: BTreeMap<u64, bool>,
    streams: BTreeMap<u32, Stream>,
    /// Frames of channels that a waiting call may have opened: hc can send the first event
    /// before its answer.
    early: Vec<Frame>,
    /// `hello` and confirmations, which go out first.
    urgent: Vec<u8>,
    /// Input and sizes, in the order of each stream. Calls have the place of `RPC`.
    queues: BTreeMap<u32, VecDeque<Vec<u8>>>,
    /// The channel that sent last.
    turn: u32,
}

impl Default for Client {
    fn default() -> Self {
        let hello = json!({
            "jsonrpc": "2.0", "id": 0, "method": "hello",
            "params": { "framed": true, "generation": GENERATION },
        });
        Self {
            connection: CONNECTIONS.fetch_add(1, Ordering::Relaxed),
            reader: Reader::default(),
            skipped: 0,
            features: None,
            last_call: 0,
            calls: BTreeMap::new(),
            streams: BTreeMap::new(),
            early: Vec::new(),
            urgent: format!("{hello}\n").into_bytes(),
            queues: BTreeMap::new(),
            turn: 0,
        }
    }
}

impl Client {
    /// The next bytes to send to hc, or nothing. Send them, and ask again until nothing is left,
    /// after every other call. Streams and calls take turns, so that no terminal waits for a paste
    /// into another one or for an upload.
    pub fn outgoing(&mut self) -> Option<Vec<u8>> {
        if !self.urgent.is_empty() {
            return Some(std::mem::take(&mut self.urgent));
        }
        let after = self
            .turn
            .checked_add(1)
            .and_then(|next| self.queues.range(next..).next());
        let channel = *after.or_else(|| self.queues.iter().next())?.0;
        self.turn = channel;
        let queue = self.queues.get_mut(&channel)?;
        let bytes = queue.pop_front();
        if queue.is_empty() {
            self.queues.remove(&channel);
        }
        bytes
    }

    /// How many bytes wait to be sent. When this grows, the connection stands still: tell the user,
    /// and send no more pieces of an upload.
    pub fn queued(&self) -> usize {
        self.urgent.len() + self.queues.values().flatten().map(Vec::len).sum::<usize>()
    }

    /// Takes bytes that hc sent, cut anywhere. Set a time limit for [`Event::Ready`]: something
    /// else than hc may never answer.
    pub fn receive(
        &mut self,
        bytes: &[u8],
        mut emit: impl FnMut(Event),
    ) -> Result<(), ClientError> {
        self.reader.push(bytes);
        while self.features.is_none() {
            let Some(line) = self.reader.line()? else {
                return Ok(());
            };
            // To look for the answer in a very long line would take long.
            if line.len() > 4 * BANNER {
                return Err(ClientError::Unexpected("this is not hc"));
            }
            // A login shell can print its own lines first.
            match find_hello(&line) {
                Some(answer) => emit(self.hello(&answer)?),
                None => {
                    self.skipped += line.len() + 1;
                    if self.skipped > BANNER {
                        return Err(ClientError::Unexpected("this is not hc"));
                    }
                }
            }
        }
        while let Some(frame) = self.reader.frame()? {
            self.frame(frame, &mut emit)?;
        }
        Ok(())
    }

    fn hello(&mut self, answer: &Value) -> Result<Event, ClientError> {
        let unexpected = ClientError::Unexpected;
        if let Some(error) = answer.get("error") {
            return Err(ClientError::Refused(CallError::read(error)));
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
    /// own functions. Only after [`Event::Ready`]. A call of more than 16 MiB is refused.
    pub fn call(&mut self, method: &str, params: Value) -> Result<CallId, WireError> {
        self.request(method, params, false)
    }

    pub fn attach(&mut self, attach: &Attach) -> Result<CallId, WireError> {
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
    pub fn subscribe(&mut self) -> Result<CallId, WireError> {
        self.request("events.subscribe", json!({}), true)
    }

    fn request(&mut self, method: &str, params: Value, opens: bool) -> Result<CallId, WireError> {
        debug_assert!(self.features.is_some(), "a call before hc is ready");
        let number = self.last_call + 1;
        let message = json!({ "jsonrpc": "2.0", "id": number, "method": method, "params": params });
        let body = Body::Data(message.to_string().into_bytes());
        let mut bytes = Vec::new();
        Frame::new(RPC, body).write(&mut bytes)?;
        self.queues.entry(RPC).or_default().push_back(bytes);
        self.last_call = number;
        self.calls.insert(number, opens);
        Ok(CallId {
            connection: self.connection,
            number,
        })
    }

    fn frame(&mut self, frame: Frame, emit: &mut impl FnMut(Event)) -> Result<(), ClientError> {
        if frame.channel == RPC {
            let Body::Data(message) = frame.body else {
                return Ok(());
            };
            return self.answer(&message, emit);
        }
        let id = StreamId {
            connection: self.connection,
            channel: frame.channel,
        };
        let Some(stream) = self.streams.get_mut(&frame.channel) else {
            return self.keep_early(frame);
        };
        match frame.body {
            Body::Data(bytes) => {
                let Some(credit) = stream.credit.checked_sub(bytes.len()) else {
                    return Err(ClientError::Unexpected("more output than we allowed"));
                };
                stream.credit = credit;
                if !stream.closing {
                    stream.waiting += bytes.len();
                    emit(Event::Output(id, bytes));
                }
            }
            Body::SizeControl { cols, rows, leads } if stream.size_control && !stream.closing => {
                emit(Event::Size {
                    stream: id,
                    cols,
                    rows,
                    leads,
                });
            }
            Body::Close(reason) => {
                self.streams.remove(&frame.channel);
                self.queues.remove(&frame.channel);
                emit(Event::Closed(
                    id,
                    serde_json::from_slice(&reason).unwrap_or(Value::Null),
                ));
            }
            _ => {}
        }
        Ok(())
    }

    /// Keeps a frame of an unknown channel while a call that opens one has no answer.
    fn keep_early(&mut self, frame: Frame) -> Result<(), ClientError> {
        if !self.calls.values().any(|opens| *opens) {
            return Ok(());
        }
        let size = |frame: &Frame| match &frame.body {
            Body::Data(bytes) | Body::Close(bytes) => bytes.len(),
            _ => 0,
        };
        let kept: usize = self.early.iter().map(size).sum();
        if kept + size(&frame) > WINDOW || self.early.len() >= 1000 {
            return Err(ClientError::Unexpected("too much output before an answer"));
        }
        self.early.push(frame);
        Ok(())
    }

    fn answer(&mut self, message: &[u8], emit: &mut impl FnMut(Event)) -> Result<(), ClientError> {
        let Ok(mut message) = serde_json::from_slice::<Value>(message) else {
            return Err(ClientError::Unexpected("a message that is no JSON"));
        };
        // A message with a method is no answer, whatever its number is.
        let number = message["id"]
            .as_u64()
            .filter(|_| message.get("method").is_none());
        let Some(number) = number else {
            return Ok(());
        };
        let Some(opens) = self.calls.remove(&number) else {
            return Ok(());
        };
        let call = CallId {
            connection: self.connection,
            number,
        };
        if let Some(error) = message.get("error") {
            emit(Event::Answer {
                call,
                result: Err(CallError::read(error)),
                stream: None,
            });
        } else {
            let result = message["result"].take();
            let stream = if opens {
                Some(self.open(&result)?)
            } else {
                None
            };
            emit(Event::Answer {
                call,
                result: Ok(result),
                stream,
            });
        }
        if opens {
            // Those of this stream are given out now. Others wait for their own answer.
            for frame in std::mem::take(&mut self.early) {
                self.frame(frame, emit)?;
            }
        }
        Ok(())
    }

    fn open(&mut self, result: &Value) -> Result<StreamId, ClientError> {
        let channel = result["channel"]
            .as_u64()
            .and_then(|c| u32::try_from(c).ok());
        let Some(channel) = channel.filter(|c| *c != RPC) else {
            return Err(ClientError::Unexpected("a stream without a channel"));
        };
        let has = |option: &str| result[option] == true && self.supports(option);
        let stream = Stream {
            credit: WINDOW,
            consumed: 0,
            waiting: 0,
            automatic_input: has("automatic_input"),
            size_control: has("size_control"),
            closing: false,
        };
        if self.streams.insert(channel, stream).is_some() {
            return Err(ClientError::Unexpected("a channel that is already open"));
        }
        Ok(StreamId {
            connection: self.connection,
            channel,
        })
    }

    /// Tells that so many bytes of [`Event::Output`] were handled, so hc may send more. Do this
    /// for hidden terminals too: hc tells that a program ended only after all its output.
    pub fn consumed(&mut self, id: StreamId, bytes: usize) {
        let Some(stream) = self.open_stream(id) else {
            return;
        };
        // Never more than was received: hc would send without a limit.
        let bytes = bytes.min(stream.waiting);
        stream.waiting -= bytes;
        stream.consumed += bytes;
        if stream.consumed >= CONFIRM {
            let credit = std::mem::take(&mut stream.consumed);
            stream.credit += credit;
            let confirmed = Frame::new(id.channel, Body::Credit(credit as u32));
            confirmed.write(&mut self.urgent).expect("a short frame");
        }
    }

    /// Sends what the user typed or pasted. It makes our size count. Returns false when the
    /// stream is over: the input is then lost, and the user must see that.
    #[must_use]
    pub fn input(&mut self, id: StreamId, bytes: &[u8]) -> bool {
        bytes
            .chunks(PIECE)
            .all(|piece| self.queue(id, Body::Data(piece.to_vec())))
            && self.open_stream(id).is_some()
    }

    /// Sends what the terminal answers by itself, such as its cursor position.
    pub fn automatic_input(&mut self, id: StreamId, bytes: &[u8]) {
        // Without the feature, hc would ignore the other kind, and the program would wait for
        // its answer.
        let tagged = self
            .open_stream(id)
            .is_some_and(|stream| stream.automatic_input);
        let body = if tagged {
            Body::AutomaticInput
        } else {
            Body::Data
        };
        for piece in bytes.chunks(PIECE) {
            self.queue(id, body(piece.to_vec()));
        }
    }

    pub fn resize(&mut self, id: StreamId, cols: u16, rows: u16) {
        self.queue(id, Body::Resize { cols, rows });
    }

    pub fn focus(&mut self, id: StreamId, focused: bool) {
        self.queue(id, Body::Focus(focused));
    }

    /// Stops a stream after the input that waits. The program keeps running. No more output
    /// comes, and then [`Event::Closed`].
    pub fn close(&mut self, id: StreamId) {
        self.queue(id, Body::Close(Vec::new()));
        if let Some(stream) = self.open_stream(id) {
            stream.closing = true;
        }
    }

    /// Returns whether the stream is open.
    fn queue(&mut self, id: StreamId, body: Body) -> bool {
        if self.open_stream(id).is_none() {
            return false;
        }
        let is_size = matches!(body, Body::Resize { .. });
        let mut bytes = Vec::new();
        Frame::new(id.channel, body)
            .write(&mut bytes)
            .expect("a piece is a short frame");
        let queue = self.queues.entry(id.channel).or_default();
        // While the connection stands still, only the last of several sizes matters. The kind of
        // a frame is its fifth byte.
        if is_size && queue.back().is_some_and(|last| last[4] == bytes[4]) {
            queue.pop_back();
        }
        queue.push_back(bytes);
        true
    }

    fn open_stream(&mut self, id: StreamId) -> Option<&mut Stream> {
        let stream = self.streams.get_mut(&id.channel)?;
        (id.connection == self.connection && !stream.closing).then_some(stream)
    }
}

impl CallError {
    fn read(error: &Value) -> Self {
        let text = |value: &Value| value.as_str().map(str::to_owned);
        Self {
            kind: text(&error["data"]["kind"]).unwrap_or_default(),
            message: text(&error["message"]).unwrap_or_default(),
            hint: text(&error["data"]["hint"]),
        }
    }
}

fn is_hello(answer: &Value) -> bool {
    answer["id"] == 0 && answer.get("method").is_none()
}

/// A login shell can print something without ending the line, before the answer of hc. That can
/// contain braces too. The answer is the rest of the line from one of them.
fn find_hello(line: &[u8]) -> Option<Value> {
    // A line with very many braces would take long, and no prompt has them.
    let braces = line.iter().enumerate().filter(|(_, byte)| **byte == b'{');
    braces
        .take(BRACES)
        .filter_map(|(at, _)| serde_json::from_slice(&line[at..]).ok())
        .find(is_hello)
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
