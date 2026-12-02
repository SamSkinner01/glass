//! Stdlib primitives the IR calls with [`crate::Rvalue::Intrinsic`] (or, for the mutating
//! ones, [`crate::InstKind::CallMut`]).
//!
//! Conventions:
//! * **Arguments are positional, receiver first**, with every default filled in by the
//!   lowering (`s.pad_left(5)` passes `' '` for `fill`; `json.decode(t)` passes `"type"` for
//!   `tag`). [`Intrinsic::arity`] counts the receiver.
//! * For a **mutating** intrinsic (`var self`: `push`, `insert`, `update`, ...) the receiver
//!   is the place of a `CallMut`, and `args` holds the rest.
//! * **Type arguments are implicit**: they come from the operand types and the destination
//!   type (`json.decode`'s `T` is the `Ok` type of the destination's `Result`).
//! * **Higher-order** intrinsics call Glass closures without Rust recursion (the VM runs them
//!   as resumable native frames).
//! * [`Intrinsic::signature`] checks argument types and returns the result type (or `None`
//!   when only the context fixes it, like `json.decode`).

use crate::types::{HandleKind, StdType, Type, TypeId, TypeTable};

/// An effect from the closed v1 set (§4.7).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Effect {
    Io,
    Fs,
    Net,
    Env,
    Clock,
    Random,
    Proc,
    State,
}

#[derive(Clone, Copy, Debug)]
pub struct IntrinsicInfo {
    pub name: &'static str,
    /// Operand count, receiver included.
    pub arity: usize,
    /// A `var self` method: the receiver is a place (use `CallMut`).
    pub mutating: bool,
    /// Calls a Glass function value passed as an argument.
    pub higher_order: bool,
    pub effect: Option<Effect>,
}

const N: u8 = 0;
const M: u8 = 1; // mutating
const H: u8 = 2; // higher-order

macro_rules! intrinsics {
    ($( $(#[$meta:meta])* $variant:ident = $name:literal, $arity:literal, $flags:expr, $effect:expr; )*) => {
        /// Every stdlib primitive. See the module docs for calling conventions.
        #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
        pub enum Intrinsic { $( $(#[$meta])* $variant, )* }

        impl Intrinsic {
            pub const ALL: &'static [Intrinsic] = &[ $( Intrinsic::$variant, )* ];

            pub fn info(self) -> IntrinsicInfo {
                match self {
                    $( Intrinsic::$variant => IntrinsicInfo {
                        name: $name,
                        arity: $arity,
                        mutating: ($flags & M) != 0,
                        higher_order: ($flags & H) != 0,
                        effect: $effect,
                    }, )*
                }
            }
        }
    };
}

use Effect::*;

intrinsics! {
    // ---- prelude ----
    Print = "print", 1, N, Some(Io);
    Eprint = "eprint", 1, N, Some(Io);
    /// `"${x}"` for one value: a String or Char prints as itself.
    Show = "show", 1, N, None;

    // ---- String ----
    StrLen = "String.len", 1, N, None;
    StrIsEmpty = "String.is_empty", 1, N, None;
    StrChars = "String.chars", 1, N, None;
    StrBytes = "String.bytes", 1, N, None;
    StrSlice = "String.slice", 3, N, None;
    StrContains = "String.contains", 2, N, None;
    StrStartsWith = "String.starts_with", 2, N, None;
    StrEndsWith = "String.ends_with", 2, N, None;
    StrIndexOf = "String.index_of", 2, N, None;
    StrSplit = "String.split", 2, N, None;
    /// Internal: `s.split(sep).len()` without building the list. The lowering emits it for
    /// that exact expression; the stdlib has no such method, so user code can't name it.
    StrSplitCount = "String.split_count", 2, N, None;
    StrSplitWhitespace = "String.split_whitespace", 1, N, None;
    StrLines = "String.lines", 1, N, None;
    StrTrim = "String.trim", 1, N, None;
    StrTrimStart = "String.trim_start", 1, N, None;
    StrTrimEnd = "String.trim_end", 1, N, None;
    StrToUpper = "String.to_upper", 1, N, None;
    StrToLower = "String.to_lower", 1, N, None;
    StrReplace = "String.replace", 3, N, None;
    StrRepeat = "String.repeat", 2, N, None;
    StrPadLeft = "String.pad_left", 3, N, None;
    StrPadRight = "String.pad_right", 3, N, None;
    StrParseInt = "String.parse_int", 1, N, None;
    StrParseFloat = "String.parse_float", 1, N, None;

    // ---- Char ----
    CharIsDigit = "Char.is_digit", 1, N, None;
    CharIsAlpha = "Char.is_alpha", 1, N, None;
    CharIsAlphanumeric = "Char.is_alphanumeric", 1, N, None;
    CharIsWhitespace = "Char.is_whitespace", 1, N, None;
    CharIsUpper = "Char.is_upper", 1, N, None;
    CharIsLower = "Char.is_lower", 1, N, None;
    CharToUpper = "Char.to_upper", 1, N, None;
    CharToLower = "Char.to_lower", 1, N, None;
    CharToDigit = "Char.to_digit", 1, N, None;
    CharCode = "Char.code", 1, N, None;
    CharFromCode = "Char.from_code", 1, N, None;

    // ---- Int ----
    IntAbs = "Int.abs", 1, N, None;
    IntMin = "Int.min", 2, N, None;
    IntMax = "Int.max", 2, N, None;
    IntClamp = "Int.clamp", 3, N, None;
    IntPow = "Int.pow", 2, N, None;
    IntToFloat = "Int.to_float", 1, N, None;
    IntWrappingAdd = "Int.wrapping_add", 2, N, None;
    IntWrappingSub = "Int.wrapping_sub", 2, N, None;
    IntWrappingMul = "Int.wrapping_mul", 2, N, None;

    // ---- Float ----
    FloatAbs = "Float.abs", 1, N, None;
    FloatSqrt = "Float.sqrt", 1, N, None;
    FloatFloor = "Float.floor", 1, N, None;
    FloatCeil = "Float.ceil", 1, N, None;
    FloatRound = "Float.round", 1, N, None;
    FloatPow = "Float.pow", 2, N, None;
    FloatMin = "Float.min", 2, N, None;
    FloatMax = "Float.max", 2, N, None;
    FloatClamp = "Float.clamp", 3, N, None;
    FloatSin = "Float.sin", 1, N, None;
    FloatCos = "Float.cos", 1, N, None;
    FloatTan = "Float.tan", 1, N, None;
    FloatExp = "Float.exp", 1, N, None;
    FloatLn = "Float.ln", 1, N, None;
    FloatLog10 = "Float.log10", 1, N, None;
    FloatAtan2 = "Float.atan2", 2, N, None;
    FloatToInt = "Float.to_int", 1, N, None;
    FloatToFixed = "Float.to_fixed", 2, N, None;
    FloatIsNan = "Float.is_nan", 1, N, None;
    FloatIsFinite = "Float.is_finite", 1, N, None;

    // ---- Bytes ----
    BytesFrom = "Bytes.from", 1, N, None;
    BytesLen = "Bytes.len", 1, N, None;
    BytesIsEmpty = "Bytes.is_empty", 1, N, None;
    BytesGet = "Bytes.get", 2, N, None;
    /// `b[i]`: panics out of range.
    BytesIndex = "Bytes.index", 2, N, None;
    BytesSlice = "Bytes.slice", 3, N, None;
    BytesToList = "Bytes.to_list", 1, N, None;
    BytesDecodeUtf8 = "Bytes.decode_utf8", 1, N, None;
    BytesPush = "Bytes.push", 2, M, None;
    /// `b[i] = byte`: panics out of range (R0003) or outside 0..=255 (R0013).
    BytesSet = "Bytes.set", 3, M, None;

    // ---- List ----
    ListLen = "List.len", 1, N, None;
    ListIsEmpty = "List.is_empty", 1, N, None;
    ListGet = "List.get", 2, N, None;
    ListFirst = "List.first", 1, N, None;
    ListLast = "List.last", 1, N, None;
    ListSlice = "List.slice", 3, N, None;
    ListContains = "List.contains", 2, N, None;
    ListIndexOf = "List.index_of", 2, N, None;
    /// Unfused `map`/`filter`/...: each is the one-stage chain (eager, element order).
    ListMap = "List.map", 2, H, None;
    ListFilter = "List.filter", 2, H, None;
    ListFlatMap = "List.flat_map", 2, H, None;
    ListFold = "List.fold", 3, H, None;
    ListAny = "List.any", 2, H, None;
    ListAll = "List.all", 2, H, None;
    ListFind = "List.find", 2, H, None;
    ListSorted = "List.sorted", 1, N, None;
    ListSortedBy = "List.sorted_by", 2, H, None;
    ListIsSorted = "List.is_sorted", 1, N, None;
    ListReversed = "List.reversed", 1, N, None;
    ListTake = "List.take", 2, N, None;
    ListSkip = "List.skip", 2, N, None;
    ListEnumerate = "List.enumerate", 1, N, None;
    ListZip = "List.zip", 2, N, None;
    ListJoin = "List.join", 2, N, None;
    ListSum = "List.sum", 1, N, None;
    ListMin = "List.min", 1, N, None;
    ListMax = "List.max", 1, N, None;
    ListMinBy = "List.min_by", 2, H, None;
    ListMaxBy = "List.max_by", 2, H, None;
    ListGroupBy = "List.group_by", 2, H, None;
    ListUnique = "List.unique", 1, N, None;
    /// `xs.par_map(f, max_tasks)`
    ListParMap = "List.par_map", 3, H, None;
    ListPush = "List.push", 2, M, None;
    ListPop = "List.pop", 1, M, None;
    ListInsert = "List.insert", 3, M, None;
    ListRemoveAt = "List.remove_at", 2, M, None;
    ListClear = "List.clear", 1, M, None;
    /// `(start..end).to_list()` / `(start..=end).to_list()`: `(start, end, inclusive)`.
    RangeToList = "Range.to_list", 3, N, None;

    // ---- Map ----
    MapFrom = "Map.from", 1, N, None;
    MapLen = "Map.len", 1, N, None;
    MapIsEmpty = "Map.is_empty", 1, N, None;
    MapGet = "Map.get", 2, N, None;
    MapContainsKey = "Map.contains_key", 2, N, None;
    MapKeys = "Map.keys", 1, N, None;
    MapValues = "Map.values", 1, N, None;
    MapEntries = "Map.entries", 1, N, None;
    /// `m.update(key:, default:, f)`: inserts `default` if missing, then moves the value out
    /// of its slot, calls `f`, and stores the result.
    MapUpdate = "Map.update", 4, M | H, None;
    MapRemove = "Map.remove", 2, M, None;
    MapClear = "Map.clear", 1, M, None;

    // ---- Set ----
    SetNew = "Set.new", 0, N, None;
    SetFrom = "Set.from", 1, N, None;
    SetLen = "Set.len", 1, N, None;
    SetIsEmpty = "Set.is_empty", 1, N, None;
    SetContains = "Set.contains", 2, N, None;
    SetUnion = "Set.union", 2, N, None;
    SetIntersection = "Set.intersection", 2, N, None;
    SetDifference = "Set.difference", 2, N, None;
    SetToList = "Set.to_list", 1, N, None;
    SetInsert = "Set.insert", 2, M, None;
    SetRemove = "Set.remove", 2, M, None;
    SetClear = "Set.clear", 1, M, None;

    // ---- Option ----
    OptionIsSome = "Option.is_some", 1, N, None;
    OptionIsNone = "Option.is_none", 1, N, None;
    OptionUnwrapOr = "Option.unwrap_or", 2, N, None;
    OptionMap = "Option.map", 2, H, None;
    OptionAndThen = "Option.and_then", 2, H, None;
    OptionOkOr = "Option.ok_or", 2, N, None;
    /// Panics (R0008) with the message on `None`.
    OptionExpect = "Option.expect", 2, N, None;

    // ---- Result ----
    ResultIsOk = "Result.is_ok", 1, N, None;
    ResultIsErr = "Result.is_err", 1, N, None;
    ResultUnwrapOr = "Result.unwrap_or", 2, N, None;
    ResultMap = "Result.map", 2, H, None;
    ResultMapErr = "Result.map_err", 2, H, None;
    ResultAndThen = "Result.and_then", 2, H, None;
    ResultOk = "Result.ok", 1, N, None;
    /// Panics (R0008) on `Err`, showing the error.
    ResultExpect = "Result.expect", 2, N, None;

    // ---- Task ----
    TaskJoin = "Task.join", 1, N, None;

    // ---- std.io ----
    IoReadLine = "io.read_line", 0, N, Some(Io);
    IoReadAll = "io.read_all", 0, N, Some(Io);

    // ---- std.fs ----
    FsReadText = "fs.read_text", 1, N, Some(Fs);
    FsReadBytes = "fs.read_bytes", 1, N, Some(Fs);
    FsWriteText = "fs.write_text", 2, N, Some(Fs);
    FsAppendText = "fs.append_text", 2, N, Some(Fs);
    FsWriteBytes = "fs.write_bytes", 2, N, Some(Fs);
    FsExists = "fs.exists", 1, N, Some(Fs);
    FsIsDir = "fs.is_dir", 1, N, Some(Fs);
    FsSize = "fs.size", 1, N, Some(Fs);
    FsListDir = "fs.list_dir", 1, N, Some(Fs);
    FsWalk = "fs.walk", 1, N, Some(Fs);
    FsMakeDir = "fs.make_dir", 1, N, Some(Fs);
    FsCopy = "fs.copy", 2, N, Some(Fs);
    FsRename = "fs.rename", 2, N, Some(Fs);
    FsRemove = "fs.remove", 1, N, Some(Fs);

    // ---- std.env, std.proc ----
    EnvGet = "env.get", 1, N, Some(Env);
    /// `proc.run(program, args)`
    ProcRun = "proc.run", 2, N, Some(Proc);

    // ---- std.json ----
    /// `json.encode(value, tag)`
    JsonEncode = "json.encode", 2, N, None;
    JsonEncodePretty = "json.encode_pretty", 2, N, None;
    /// `json.decode(text, tag)`: `T` is the destination's `Ok` type.
    JsonDecode = "json.decode", 2, N, None;

    // ---- std.csv ----
    CsvDecode = "csv.decode", 1, N, None;
    CsvEncode = "csv.encode", 1, N, None;
    CsvParse = "csv.parse", 1, N, None;

    // ---- std.cli ----
    /// `cli.parse(args)`: `T` is the destination's `Ok` type. `--help` prints help and exits 0.
    CliParse = "cli.parse", 1, N, Some(Io);

    // ---- std.http ----
    /// `http.get(url, headers, timeout_ms)`
    HttpGet = "http.get", 3, N, Some(Net);
    /// `http.post(url, body, headers, timeout_ms)`
    HttpPost = "http.post", 4, N, Some(Net);
    /// `http.send(method, url, body, headers, timeout_ms)`
    HttpSend = "http.send", 5, N, Some(Net);
    /// `http.listen(port, host)`: binds, behind the `net=listen:PORT` check (ADR-252).
    HttpListen = "http.listen", 2, N, Some(Net);
    ServerPort = "Server.port", 1, N, None;
    /// `server.serve(handler)`: a task per request until the serving task is cancelled.
    ServerServe = "Server.serve", 2, H, Some(Net);

    // ---- std.net ----
    /// `net.connect(host, port, timeout_ms)`
    NetConnect = "net.connect", 3, N, Some(Net);
    /// `net.listen(port, host)`: binds, behind the `net=listen:PORT` check (ADR-252).
    NetListen = "net.listen", 2, N, Some(Net);
    ListenerPort = "Listener.port", 1, N, None;
    /// `listener.serve(handler)`: a task per connection until the serving task is cancelled.
    ListenerServe = "Listener.serve", 2, H, Some(Net);
    ConnRead = "Conn.read", 2, N, Some(Net);
    ConnReadLine = "Conn.read_line", 1, N, Some(Net);
    ConnWrite = "Conn.write", 2, N, Some(Net);
    ConnWriteText = "Conn.write_text", 2, N, Some(Net);
    ConnClose = "Conn.close", 1, N, Some(Net);

    // ---- std.sync ----
    AtomNew = "Atom.new", 1, N, None;
    AtomGet = "Atom.get", 1, N, Some(State);
    AtomSet = "Atom.set", 2, N, Some(State);
    AtomUpdate = "Atom.update", 2, H, Some(State);
    AtomUpdateAndGet = "Atom.update_and_get", 2, H, Some(State);

    // ---- std.time ----
    TimeNow = "time.now", 0, N, Some(Clock);
    TimeUnixMs = "time.unix_ms", 0, N, Some(Clock);
    TimeSleep = "time.sleep", 1, N, Some(Clock);
    TimeFormatIso = "time.format_iso", 1, N, None;
    TimeParseIso = "time.parse_iso", 1, N, None;
    InstantElapsedMs = "Instant.elapsed_ms", 1, N, Some(Clock);

    // ---- std.random ----
    /// `random.int(min, max)`, both ends included
    RandomInt = "random.int", 2, N, Some(Random);
    RandomFloat = "random.float", 0, N, Some(Random);
    RandomChoice = "random.choice", 1, N, Some(Random);
    RandomShuffled = "random.shuffled", 1, N, Some(Random);

    // ---- std.regex ----
    RegexNew = "regex.new", 1, N, None;
    RegexIsMatch = "Regex.is_match", 2, N, None;
    RegexFind = "Regex.find", 2, N, None;
    RegexFindAll = "Regex.find_all", 2, N, None;
    RegexCaptures = "Regex.captures", 2, N, None;
    RegexReplaceAll = "Regex.replace_all", 3, N, None;
    RegexSplit = "Regex.split", 2, N, None;
}

impl Intrinsic {
    pub fn name(self) -> &'static str {
        self.info().name
    }

    /// Operand count, receiver included.
    pub fn arity(self) -> usize {
        self.info().arity
    }

    pub fn is_mutating(self) -> bool {
        self.info().mutating
    }

    pub fn is_higher_order(self) -> bool {
        self.info().higher_order
    }

    pub fn effect(self) -> Option<Effect> {
        self.info().effect
    }

    /// Looks an intrinsic up by its printed name (`"List.push"`).
    pub fn from_name(name: &str) -> Option<Intrinsic> {
        Intrinsic::ALL.iter().copied().find(|i| i.name() == name)
    }

    /// Checks the argument types (receiver first) and returns the result type, or
    /// `Ok(None)` when the result type comes only from context (`json.decode`, `cli.parse`,
    /// `csv.decode`, `panic`-like generic results). Interns any types it needs.
    pub fn signature(self, t: &mut TypeTable, args: &[TypeId]) -> Result<Option<TypeId>, String> {
        use Intrinsic::*;
        if args.len() != self.arity() {
            return Err(format!("{} takes {} operands (receiver included), got {}", self.name(), self.arity(), args.len()));
        }
        let s = TypeId::STRING;
        let i = TypeId::INT;
        let f = TypeId::FLOAT;
        let b = TypeId::BOOL;
        let c = TypeId::CHAR;
        let u = TypeId::UNIT;
        let by = TypeId::BYTES;
        let sig = Checker { t: &*t, args, name: self.name() };
        // Simple fixed signatures.
        let fixed: Option<(&[TypeId], TypeId)> = match self {
            StrLen => Some((&[s], i)),
            StrIsEmpty => Some((&[s], b)),
            StrBytes => Some((&[s], by)),
            StrSlice => Some((&[s, i, i], s)),
            StrContains | StrStartsWith | StrEndsWith => Some((&[s, s], b)),
            StrTrim | StrTrimStart | StrTrimEnd | StrToUpper | StrToLower => Some((&[s], s)),
            StrReplace => Some((&[s, s, s], s)),
            StrRepeat => Some((&[s, i], s)),
            StrPadLeft | StrPadRight => Some((&[s, i, c], s)),
            CharIsDigit | CharIsAlpha | CharIsAlphanumeric | CharIsWhitespace | CharIsUpper | CharIsLower => {
                Some((&[c], b))
            }
            CharToUpper | CharToLower => Some((&[c], c)),
            CharCode => Some((&[c], i)),
            IntAbs => Some((&[i], i)),
            IntMin | IntMax | IntPow | IntWrappingAdd | IntWrappingSub | IntWrappingMul => Some((&[i, i], i)),
            IntClamp => Some((&[i, i, i], i)),
            IntToFloat => Some((&[i], f)),
            FloatAbs | FloatSqrt | FloatFloor | FloatCeil | FloatRound | FloatSin | FloatCos | FloatTan | FloatExp
            | FloatLn | FloatLog10 => Some((&[f], f)),
            FloatPow | FloatMin | FloatMax | FloatAtan2 => Some((&[f, f], f)),
            FloatClamp => Some((&[f, f, f], f)),
            FloatToInt => Some((&[f], i)),
            FloatToFixed => Some((&[f, i], s)),
            FloatIsNan | FloatIsFinite => Some((&[f], b)),
            BytesLen => Some((&[by], i)),
            BytesIsEmpty => Some((&[by], b)),
            BytesIndex => Some((&[by, i], i)),
            BytesSlice => Some((&[by, i, i], by)),
            BytesPush => Some((&[by, i], u)),
            BytesSet => Some((&[by, i, i], u)),
            IoReadAll => Some((&[], s)),
            FsExists | FsIsDir => Some((&[s], b)),
            JsonEncode | JsonEncodePretty => None,
            TimeUnixMs => Some((&[], i)),
            TimeSleep => Some((&[i], u)),
            TimeFormatIso => Some((&[i], s)),
            RandomInt => Some((&[i, i], i)),
            RandomFloat => Some((&[], f)),
            _ => None,
        };
        if let Some((params, ret)) = fixed {
            for (k, p) in params.iter().enumerate() {
                sig.expect(k, *p)?;
            }
            return Ok(Some(ret));
        }
        let opt = |t: &mut TypeTable, x: TypeId| t.option(x);
        Ok(match self {
            Print | Eprint => Some(u),
            Show => Some(s),
            StrChars => Some(t.list(c)),
            StrIndexOf => {
                sig.expect(0, s)?;
                sig.expect(1, s)?;
                Some(opt(t, i))
            }
            StrSplit => {
                sig.expect(0, s)?;
                sig.expect(1, s)?;
                Some(t.list(s))
            }
            StrSplitCount => {
                sig.expect(0, s)?;
                sig.expect(1, s)?;
                Some(TypeId::INT)
            }
            StrSplitWhitespace | StrLines => {
                sig.expect(0, s)?;
                Some(t.list(s))
            }
            StrParseInt => {
                sig.expect(0, s)?;
                Some(opt(t, i))
            }
            StrParseFloat => {
                sig.expect(0, s)?;
                Some(opt(t, f))
            }
            CharToDigit => {
                sig.expect(0, c)?;
                Some(opt(t, i))
            }
            CharFromCode => {
                sig.expect(0, i)?;
                Some(opt(t, c))
            }
            BytesFrom => {
                let l = t.list(i);
                Checker { t: &*t, args, name: self.name() }.expect(0, l)?;
                Some(by)
            }
            BytesGet => {
                sig.expect(0, by)?;
                sig.expect(1, i)?;
                Some(opt(t, i))
            }
            BytesToList => {
                sig.expect(0, by)?;
                Some(t.list(i))
            }
            BytesDecodeUtf8 => {
                sig.expect(0, by)?;
                Some(opt(t, s))
            }
            ListLen => {
                sig.list(0)?;
                Some(i)
            }
            ListIsEmpty => {
                sig.list(0)?;
                Some(b)
            }
            ListGet => {
                let e = sig.list(0)?;
                sig.expect(1, i)?;
                Some(opt(t, e))
            }
            ListFirst | ListLast | ListMin | ListMax => {
                let e = sig.list(0)?;
                Some(opt(t, e))
            }
            ListSlice => {
                sig.list(0)?;
                sig.expect(1, i)?;
                sig.expect(2, i)?;
                Some(args[0])
            }
            ListContains => {
                let e = sig.list(0)?;
                sig.expect(1, e)?;
                Some(b)
            }
            ListIndexOf => {
                let e = sig.list(0)?;
                sig.expect(1, e)?;
                Some(opt(t, i))
            }
            ListMap => {
                let e = sig.list(0)?;
                let r = sig.func(1, &[e])?;
                Some(t.list(r))
            }
            ListParMap => {
                let e = sig.list(0)?;
                let r = sig.func(1, &[e])?;
                sig.expect(2, i)?;
                Some(t.list(r))
            }
            ListFilter => {
                let e = sig.list(0)?;
                sig.func_ret(1, &[e], b)?;
                Some(args[0])
            }
            ListFlatMap => {
                let e = sig.list(0)?;
                let r = sig.func(1, &[e])?;
                sig.t.list_elem(r).ok_or_else(|| format!("{}: the function must return a List", self.name()))?;
                Some(r)
            }
            ListFold => {
                let e = sig.list(0)?;
                let a = args[1];
                sig.func_ret(2, &[a, e], a)?;
                Some(a)
            }
            ListAny | ListAll => {
                let e = sig.list(0)?;
                sig.func_ret(1, &[e], b)?;
                Some(b)
            }
            ListFind => {
                let e = sig.list(0)?;
                sig.func_ret(1, &[e], b)?;
                Some(opt(t, e))
            }
            ListSorted | ListReversed | ListUnique => {
                sig.list(0)?;
                Some(args[0])
            }
            ListSortedBy => {
                let e = sig.list(0)?;
                sig.func(1, &[e])?;
                Some(args[0])
            }
            ListMinBy | ListMaxBy => {
                let e = sig.list(0)?;
                sig.func(1, &[e])?;
                Some(opt(t, e))
            }
            ListGroupBy => {
                let e = sig.list(0)?;
                let k = sig.func(1, &[e])?;
                Some(t.map(k, args[0]))
            }
            ListIsSorted => {
                sig.list(0)?;
                Some(b)
            }
            ListTake | ListSkip => {
                sig.list(0)?;
                sig.expect(1, i)?;
                Some(args[0])
            }
            ListEnumerate => {
                let e = sig.list(0)?;
                let tup = t.tuple(vec![i, e]);
                Some(t.list(tup))
            }
            ListZip => {
                let e = sig.list(0)?;
                let e2 = sig.list(1)?;
                let tup = t.tuple(vec![e, e2]);
                Some(t.list(tup))
            }
            ListJoin => {
                sig.list(0)?;
                sig.expect(1, s)?;
                Some(s)
            }
            ListSum => {
                let e = sig.list(0)?;
                if e != i && e != f {
                    return Err(format!("List.sum needs List[Int] or List[Float], got {}", t.display(args[0])));
                }
                Some(e)
            }
            ListPush => {
                let e = sig.list(0)?;
                sig.expect(1, e)?;
                Some(u)
            }
            ListPop => {
                let e = sig.list(0)?;
                Some(opt(t, e))
            }
            ListInsert => {
                let e = sig.list(0)?;
                sig.expect(1, i)?;
                sig.expect(2, e)?;
                Some(u)
            }
            ListRemoveAt => {
                sig.list(0)?;
                sig.expect(1, i)?;
                Some(u)
            }
            ListClear | MapClear | SetClear => Some(u),
            RangeToList => {
                sig.expect(0, i)?;
                sig.expect(1, i)?;
                sig.expect(2, b)?;
                Some(t.list(i))
            }
            MapFrom => {
                let e = sig.list(0)?;
                match sig.t.get(e) {
                    Type::Tuple(kv) if kv.len() == 2 => {
                        let (k, v) = (kv[0], kv[1]);
                        Some(t.map(k, v))
                    }
                    _ => return Err("Map.from needs a List[(K, V)]".into()),
                }
            }
            MapLen => {
                sig.map(0)?;
                Some(i)
            }
            MapIsEmpty => {
                sig.map(0)?;
                Some(b)
            }
            MapGet => {
                let (k, v) = sig.map(0)?;
                sig.expect(1, k)?;
                Some(opt(t, v))
            }
            MapContainsKey => {
                let (k, _) = sig.map(0)?;
                sig.expect(1, k)?;
                Some(b)
            }
            MapKeys => {
                let (k, _) = sig.map(0)?;
                Some(t.list(k))
            }
            MapValues => {
                let (_, v) = sig.map(0)?;
                Some(t.list(v))
            }
            MapEntries => {
                let (k, v) = sig.map(0)?;
                let e = t.entry(k, v);
                Some(t.list(e))
            }
            MapUpdate => {
                let (k, v) = sig.map(0)?;
                sig.expect(1, k)?;
                sig.expect(2, v)?;
                sig.func_ret(3, &[v], v)?;
                Some(u)
            }
            MapRemove => {
                let (k, _) = sig.map(0)?;
                sig.expect(1, k)?;
                Some(u)
            }
            SetNew => None,
            SetFrom => {
                let e = sig.list(0)?;
                Some(t.set(e))
            }
            SetLen => {
                sig.set(0)?;
                Some(i)
            }
            SetIsEmpty => {
                sig.set(0)?;
                Some(b)
            }
            SetContains => {
                let e = sig.set(0)?;
                sig.expect(1, e)?;
                Some(b)
            }
            SetUnion | SetIntersection | SetDifference => {
                sig.set(0)?;
                sig.expect(1, args[0])?;
                Some(args[0])
            }
            SetToList => {
                let e = sig.set(0)?;
                Some(t.list(e))
            }
            SetInsert | SetRemove => {
                let e = sig.set(0)?;
                sig.expect(1, e)?;
                Some(u)
            }
            OptionIsSome | OptionIsNone => {
                sig.option(0)?;
                Some(b)
            }
            OptionUnwrapOr => {
                let x = sig.option(0)?;
                sig.expect(1, x)?;
                Some(x)
            }
            OptionMap => {
                let x = sig.option(0)?;
                let r = sig.func(1, &[x])?;
                Some(opt(t, r))
            }
            OptionAndThen => {
                let x = sig.option(0)?;
                let r = sig.func(1, &[x])?;
                if !sig.t.is_option(r) {
                    return Err("Option.and_then's function must return an Option".into());
                }
                Some(r)
            }
            OptionOkOr => {
                let x = sig.option(0)?;
                let e = args[1];
                Some(t.result(x, e))
            }
            OptionExpect => {
                let x = sig.option(0)?;
                sig.expect(1, s)?;
                Some(x)
            }
            ResultIsOk | ResultIsErr => {
                sig.result(0)?;
                Some(b)
            }
            ResultUnwrapOr => {
                let (x, _) = sig.result(0)?;
                sig.expect(1, x)?;
                Some(x)
            }
            ResultMap => {
                let (x, e) = sig.result(0)?;
                let r = sig.func(1, &[x])?;
                Some(t.result(r, e))
            }
            ResultMapErr => {
                let (x, e) = sig.result(0)?;
                let r = sig.func(1, &[e])?;
                Some(t.result(x, r))
            }
            ResultAndThen => {
                let (x, _) = sig.result(0)?;
                let r = sig.func(1, &[x])?;
                if !sig.t.is_result(r) {
                    return Err("Result.and_then's function must return a Result".into());
                }
                Some(r)
            }
            ResultOk => {
                let (x, _) = sig.result(0)?;
                Some(opt(t, x))
            }
            ResultExpect => {
                let (x, _) = sig.result(0)?;
                sig.expect(1, s)?;
                Some(x)
            }
            TaskJoin => match sig.t.get(args[0]) {
                Type::Task(x) => Some(*x),
                _ => return Err("Task.join needs a Task".into()),
            },
            IoReadLine => Some(opt(t, s)),
            FsReadText => {
                sig.expect(0, s)?;
                let e = t.std(StdType::FsError);
                Some(t.result(s, e))
            }
            FsReadBytes => {
                sig.expect(0, s)?;
                let e = t.std(StdType::FsError);
                Some(t.result(by, e))
            }
            FsWriteText | FsAppendText | FsCopy | FsRename => {
                sig.expect(0, s)?;
                sig.expect(1, s)?;
                let e = t.std(StdType::FsError);
                Some(t.result(u, e))
            }
            FsWriteBytes => {
                sig.expect(0, s)?;
                sig.expect(1, by)?;
                let e = t.std(StdType::FsError);
                Some(t.result(u, e))
            }
            FsSize => {
                sig.expect(0, s)?;
                let e = t.std(StdType::FsError);
                Some(t.result(i, e))
            }
            FsListDir | FsWalk => {
                sig.expect(0, s)?;
                let e = t.std(StdType::FsError);
                let l = t.list(s);
                Some(t.result(l, e))
            }
            FsMakeDir | FsRemove => {
                sig.expect(0, s)?;
                let e = t.std(StdType::FsError);
                Some(t.result(u, e))
            }
            EnvGet => {
                sig.expect(0, s)?;
                Some(opt(t, s))
            }
            ProcRun => {
                sig.expect(0, s)?;
                let l = t.list(s);
                Checker { t: &*t, args, name: self.name() }.expect(1, l)?;
                let o = t.std(StdType::ProcOutput);
                let e = t.std(StdType::ProcError);
                Some(t.result(o, e))
            }
            JsonEncode | JsonEncodePretty => {
                sig.expect(1, s)?;
                Some(s)
            }
            JsonDecode => {
                sig.expect(0, s)?;
                sig.expect(1, s)?;
                None
            }
            CsvDecode => {
                sig.expect(0, s)?;
                None
            }
            CsvEncode => {
                sig.list(0)?;
                Some(s)
            }
            CsvParse => {
                sig.expect(0, s)?;
                let row = t.list(s);
                let rows = t.list(row);
                let e = t.std(StdType::CsvError);
                Some(t.result(rows, e))
            }
            CliParse => {
                let l = t.list(s);
                Checker { t: &*t, args, name: self.name() }.expect(0, l)?;
                None
            }
            HttpGet | HttpPost | HttpSend => {
                let ss = t.map(s, s);
                let sig = Checker { t: &*t, args, name: self.name() };
                let n = args.len();
                for k in 0..n - 2 {
                    sig.expect(k, s)?;
                }
                sig.expect(n - 2, ss)?;
                sig.expect(n - 1, i)?;
                let r = t.std(StdType::HttpResponse);
                let e = t.std(StdType::HttpError);
                Some(t.result(r, e))
            }
            HttpListen => {
                sig.expect(0, i)?;
                sig.expect(1, s)?;
                let server = t.handle(HandleKind::Server);
                let e = t.std(StdType::HttpError);
                Some(t.result(server, e))
            }
            ServerPort => {
                sig.handle(0, HandleKind::Server)?;
                Some(i)
            }
            ServerServe => {
                sig.handle(0, HandleKind::Server)?;
                let req = t.std(StdType::HttpRequest);
                let resp = t.std(StdType::HttpResponse);
                let sig = Checker { t: &*t, args, name: self.name() };
                sig.func_ret(1, &[req], resp)?;
                let e = t.std(StdType::HttpError);
                Some(t.result(u, e))
            }
            NetConnect => {
                sig.expect(0, s)?;
                sig.expect(1, i)?;
                sig.expect(2, i)?;
                let conn = t.handle(HandleKind::Conn);
                let e = t.std(StdType::NetError);
                Some(t.result(conn, e))
            }
            NetListen => {
                sig.expect(0, i)?;
                sig.expect(1, s)?;
                let listener = t.handle(HandleKind::Listener);
                let e = t.std(StdType::NetError);
                Some(t.result(listener, e))
            }
            ListenerPort => {
                sig.handle(0, HandleKind::Listener)?;
                Some(i)
            }
            ListenerServe => {
                sig.handle(0, HandleKind::Listener)?;
                let conn = t.handle(HandleKind::Conn);
                let sig = Checker { t: &*t, args, name: self.name() };
                sig.func_ret(1, &[conn], u)?;
                let e = t.std(StdType::NetError);
                Some(t.result(u, e))
            }
            ConnRead => {
                sig.handle(0, HandleKind::Conn)?;
                sig.expect(1, i)?;
                let e = t.std(StdType::NetError);
                Some(t.result(by, e))
            }
            ConnReadLine => {
                sig.handle(0, HandleKind::Conn)?;
                let o = t.option(s);
                let e = t.std(StdType::NetError);
                Some(t.result(o, e))
            }
            ConnWrite => {
                sig.handle(0, HandleKind::Conn)?;
                sig.expect(1, by)?;
                let e = t.std(StdType::NetError);
                Some(t.result(u, e))
            }
            ConnWriteText => {
                sig.handle(0, HandleKind::Conn)?;
                sig.expect(1, s)?;
                let e = t.std(StdType::NetError);
                Some(t.result(u, e))
            }
            ConnClose => {
                sig.handle(0, HandleKind::Conn)?;
                Some(u)
            }
            AtomNew => Some(t.atom(args[0])),
            AtomGet => Some(sig.atom(0)?),
            AtomSet => {
                let x = sig.atom(0)?;
                sig.expect(1, x)?;
                Some(u)
            }
            AtomUpdate => {
                let x = sig.atom(0)?;
                sig.func_ret(1, &[x], x)?;
                Some(u)
            }
            AtomUpdateAndGet => {
                let x = sig.atom(0)?;
                sig.func_ret(1, &[x], x)?;
                Some(x)
            }
            TimeNow => Some(t.handle(HandleKind::Instant)),
            TimeParseIso => {
                sig.expect(0, s)?;
                Some(opt(t, i))
            }
            InstantElapsedMs => {
                sig.handle(0, HandleKind::Instant)?;
                Some(i)
            }
            RandomChoice => {
                let e = sig.list(0)?;
                Some(opt(t, e))
            }
            RandomShuffled => {
                sig.list(0)?;
                Some(args[0])
            }
            RegexNew => {
                sig.expect(0, s)?;
                let r = t.handle(HandleKind::Regex);
                let e = t.std(StdType::RegexError);
                Some(t.result(r, e))
            }
            RegexIsMatch => {
                sig.handle(0, HandleKind::Regex)?;
                sig.expect(1, s)?;
                Some(b)
            }
            RegexFind => {
                sig.handle(0, HandleKind::Regex)?;
                sig.expect(1, s)?;
                let m = t.std(StdType::RegexMatch);
                Some(opt(t, m))
            }
            RegexFindAll | RegexSplit => {
                sig.handle(0, HandleKind::Regex)?;
                sig.expect(1, s)?;
                Some(t.list(s))
            }
            RegexCaptures => {
                sig.handle(0, HandleKind::Regex)?;
                sig.expect(1, s)?;
                let l = t.list(s);
                Some(opt(t, l))
            }
            RegexReplaceAll => {
                sig.handle(0, HandleKind::Regex)?;
                sig.expect(1, s)?;
                sig.expect(2, s)?;
                Some(s)
            }
            _ => unreachable!("{} has a fixed signature", self.name()),
        })
    }
}

struct Checker<'a> {
    t: &'a TypeTable,
    args: &'a [TypeId],
    name: &'static str,
}

impl Checker<'_> {
    fn expect(&self, k: usize, ty: TypeId) -> Result<(), String> {
        if self.args[k] == ty {
            Ok(())
        } else {
            Err(format!(
                "{}: operand {} should be {}, found {}",
                self.name,
                k,
                self.t.display(ty),
                self.t.display(self.args[k])
            ))
        }
    }

    fn wrong(&self, k: usize, what: &str) -> String {
        format!("{}: operand {} should be {}, found {}", self.name, k, what, self.t.display(self.args[k]))
    }

    fn list(&self, k: usize) -> Result<TypeId, String> {
        self.t.list_elem(self.args[k]).ok_or_else(|| self.wrong(k, "a List"))
    }

    fn set(&self, k: usize) -> Result<TypeId, String> {
        self.t.set_elem(self.args[k]).ok_or_else(|| self.wrong(k, "a Set"))
    }

    fn map(&self, k: usize) -> Result<(TypeId, TypeId), String> {
        self.t.map_parts(self.args[k]).ok_or_else(|| self.wrong(k, "a Map"))
    }

    fn option(&self, k: usize) -> Result<TypeId, String> {
        self.t.option_inner(self.args[k]).ok_or_else(|| self.wrong(k, "an Option"))
    }

    fn result(&self, k: usize) -> Result<(TypeId, TypeId), String> {
        self.t.result_parts(self.args[k]).ok_or_else(|| self.wrong(k, "a Result"))
    }

    fn atom(&self, k: usize) -> Result<TypeId, String> {
        match self.t.get(self.args[k]) {
            Type::Atom(x) => Ok(*x),
            _ => Err(self.wrong(k, "an Atom")),
        }
    }

    fn handle(&self, k: usize, kind: HandleKind) -> Result<(), String> {
        match self.t.get(self.args[k]) {
            Type::Handle(h) if *h == kind => Ok(()),
            _ => Err(self.wrong(k, kind.name())),
        }
    }

    /// Operand `k` is a function taking `params`; returns its result type.
    fn func(&self, k: usize, params: &[TypeId]) -> Result<TypeId, String> {
        match self.t.fn_parts(self.args[k]) {
            Some((ps, r)) if ps == params => Ok(r),
            _ => {
                let want: Vec<String> = params.iter().map(|p| self.t.display(*p)).collect();
                Err(self.wrong(k, &format!("a fn({}) -> _", want.join(", "))))
            }
        }
    }

    fn func_ret(&self, k: usize, params: &[TypeId], ret: TypeId) -> Result<(), String> {
        let r = self.func(k, params)?;
        if r == ret {
            Ok(())
        } else {
            Err(format!("{}: operand {} must return {}, returns {}", self.name, k, self.t.display(ret), self.t.display(r)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_unique_and_round_trip() {
        let mut seen = std::collections::HashSet::new();
        for i in Intrinsic::ALL {
            assert!(seen.insert(i.name()), "duplicate {}", i.name());
            assert_eq!(Intrinsic::from_name(i.name()), Some(*i));
        }
    }

    #[test]
    fn signatures() {
        let mut t = TypeTable::new();
        let li = t.list(TypeId::INT);
        let oi = t.option(TypeId::INT);
        assert_eq!(Intrinsic::ListGet.signature(&mut t, &[li, TypeId::INT]), Ok(Some(oi)));
        assert!(Intrinsic::ListGet.signature(&mut t, &[li, TypeId::STRING]).is_err());
        assert!(Intrinsic::ListGet.signature(&mut t, &[li]).is_err());
        let f = t.func(vec![TypeId::INT], TypeId::STRING);
        let ls = t.list(TypeId::STRING);
        assert_eq!(Intrinsic::ListMap.signature(&mut t, &[li, f]), Ok(Some(ls)));
        assert_eq!(Intrinsic::JsonDecode.signature(&mut t, &[TypeId::STRING, TypeId::STRING]), Ok(None));
    }
}
