//! Shared by the commands that read and write individual records.
use std::{fmt, io::Write, str::FromStr};
use serde::de::DeserializeOwned;
use std::path::{Path, PathBuf};
use serde_json::Value;
use crate::http::answer::{BODY_MOST, TEXTS_TOO_LARGE, files_part};
use super::{client::{self, Failure}, output_error, request};

// Only full ids go into a request path or query.
#[derive(Clone)]
pub struct Id(String);

impl FromStr for Id {
    type Err = String;
    fn from_str(s: &str) -> Result<Self,String> {
        crate::ids::canonical_id("record",s).map(|s| Id(s.to_owned())).map_err(|e| e.to_string())
    }
}

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { f.write_str(&self.0) }
}

pub(super) fn get<T: DeserializeOwned>(path: &str) -> Result<T,Failure> {
    serde_json::from_value(request(path,None)?).map_err(|_|client::failed())
}

#[derive(serde::Deserialize)]
pub(super) struct Items<T> { pub items: Vec<T> }

pub(super) fn print(text: String, out: &mut impl Write) -> Result<(),Failure> {
    if text.is_empty() { return Ok(()) }
    writeln!(out,"{text}").or_else(output_error)
}

/// A list field, including quotes, escapes and any cut mark, fits in 256 bytes.
pub(super) fn short(s: String) -> String {
    let mut field = String::from("\"");
    let mut end = 1;
    for c in s.chars().filter(|c| !c.is_control() && !matches!(c,'\u{2028}'|'\u{2029}')) {
        if c == '\'' { field.push(c); } else { field.extend(c.escape_debug()); }
        if field.len() + 1 > 256 {
            field.truncate(end);
            field += "[cut]";
            break
        }
        if field.len() + "[cut]\"".len() <= 256 { end = field.len(); }
    }
    field + "\""
}

/// The JSON of a request to `route` over [`BODY_MOST`]: where files can be sent, a long text
/// goes into one.
pub(super) fn over(route: &str) -> fn() -> Failure {
    if files_part(route).is_some() { || (2,TEXTS_TOO_LARGE.into()) } else { too_large }
}

fn too_large() -> Failure {
    (2,format!("a body holds at most {BODY_MOST} bytes"))
}

pub(super) fn read(path: &Path) -> Result<String,Failure> {
    super::chat::read(path,BODY_MOST,too_large)
}

/// The list of `--findings` or `--outputs` is read up to this, far over the [`BODY_MOST`] of what is sent
/// of it: white space, escapes and the paths of its files stay here.
const LIST_FILE_MOST: usize = 16 << 20;

pub(super) fn read_list(path: &Path) -> Result<String,Failure> {
    super::chat::read(path,LIST_FILE_MOST,|| (2,format!("the file of --findings or --outputs holds at most {} MiB",LIST_FILE_MOST >> 20)))
}

/// Standard input (`-`) can be read once.
pub(super) fn once<'a>(files: impl Iterator<Item = &'a Path>) -> Result<(),Failure> {
    if files.filter(|f| *f == Path::new("-")).count() > 1 { return Err((2,"use standard input only once".into())) }
    Ok(())
}

/// A text of a request to `route`.
pub(super) fn read_for(route: &str, path: &Path) -> Result<String,Failure> {
    super::chat::read(path,BODY_MOST,over(route))
}

pub(super) fn post(path: &str, body: Value) -> Result<Value,Failure> { post_with(path,body,&[]) }

pub(super) fn post_with(path: &str, body: Value, attach: &[PathBuf]) -> Result<Value,Failure> {
    let bytes = body.to_string();
    if bytes.len() > BODY_MOST { return Err(over(path)()) }
    Ok(super::chat::send(path,&bytes,attach)?["recorded"].take())
}

pub(super) fn string(value: &Value) -> Result<&str,Failure> {
    value.as_str().ok_or_else(client::failed)
}

#[derive(clap::Args)]
#[group(multiple=false)]
pub struct Text {
    #[arg(long, allow_hyphen_values=true)]
    text: Option<String>,
    #[arg(long)]
    pub file: Option<PathBuf>,
}

impl Text {
    pub(super) fn optional(self) -> Result<Option<String>,Failure> {
        match self.file {
            Some(path) => read(&path).map(Some),
            None => Ok(self.text),
        }
    }

    pub(super) fn read(self) -> Result<String,Failure> {
        Ok(self.optional()?.expect("clap requires text or a file"))
    }

    /// [`Text::read`] for a request to `route`.
    pub(super) fn read_to(self, route: &str) -> Result<String,Failure> {
        match self.file {
            Some(path) => read_for(route,&path),
            None => Ok(self.text.expect("clap requires text or a file")),
        }
    }

    /// [`Text::read_to`] of what can come without: empty when neither is given.
    pub(super) fn any_to(self, route: &str) -> Result<String,Failure> {
        if self.text.is_none() && self.file.is_none() { return Ok(String::new()) }
        self.read_to(route)
    }

    pub(super) fn check_stdin(&self, files: &[PathBuf]) -> Result<(),Failure> {
        once(files.iter().chain(&self.file).map(PathBuf::as_path))
    }
}

pub(super) struct Budget {
    left: usize,
    cut: bool,
}

impl Budget {
    pub fn new(full: bool) -> Self {
        Self { left: if full { usize::MAX } else { 16 << 10 }, cut: false }
    }

    pub fn body(&mut self, out: &mut String, raw: &str) {
        let n = raw.floor_char_boundary(self.left.min(raw.len()));
        self.cut |= n < raw.len();
        self.left = if self.cut { 0 } else { self.left - n };
        if n > 0 { super::brief::body(out,&raw[..n]); }
    }

    pub fn finish(self, out: &mut String, command: &str) {
        if self.cut { *out += &format!("\n[cut: workriver {command} --full]"); }
    }
}

pub(super) fn preview(out: &mut String, text: &str, long: bool, command: Option<&str>) {
    let normalized = text.replace("\r\n","\n").replace(['\r','\u{85}','\u{2028}','\u{2029}'],"\n");
    let mut lines = normalized.lines();
    for line in lines.by_ref().take(12) { super::brief::body(out,line); }
    let more = lines.count();
    if more > 0 || long {
        *out += &match command {
            Some(cmd) => format!("\n[cut: workriver {cmd}]"),
            None => format!("\n[cut: {more} more lines]"),
        };
    }
}
