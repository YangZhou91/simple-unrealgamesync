// Test-only CLI fixture: no network or subprocesses.
use serde::Deserialize;
use std::{fs,io::{self,Write},process,thread,time::Duration};
#[derive(Deserialize)]
struct Invocation {args:Vec<String>,#[serde(default)]stdout:String,#[serde(default)]stderr:String,#[serde(default)]exit:i32,#[serde(default)]block:bool}
fn main(){if let Err(error)=run(){eprintln!("fake-cli fixture rejected: {error}");process::exit(97);}}
fn run()->Result<(),Box<dyn std::error::Error>>{
 let cwd=std::env::current_dir()?;let fixture=cwd.join(".sugs-functional-fixture");
 if fs::read_to_string(fixture.join("marker"))?.trim()!="SUGS-SYNTHETIC-ONLY"{return Err("not a synthetic fixture root".into());}
 let calls:Vec<Invocation>=serde_json::from_slice(&fs::read(fixture.join("script.json"))?)?;
 let actual:Vec<String>=std::env::args().skip(1).collect();let index_path=fixture.join("next");
 let index:usize=fs::read_to_string(&index_path)?.trim().parse()?;
 let mut log=fs::OpenOptions::new().create(true).append(true).open(fixture.join("trace.jsonl"))?;
 writeln!(log,"{}",serde_json::json!({"index":index,"cwd":cwd,"args":actual}))?;
 let expected=calls.get(index).ok_or("unexpected extra CLI call")?;
 if actual!=expected.args{return Err(format!("call {index}: argv mismatch; expected {:?}, actual {:?}",expected.args,actual).into());}
 fs::write(index_path,(index+1).to_string())?;
 print!("{}",expected.stdout);eprint!("{}",expected.stderr);io::stdout().flush()?;io::stderr().flush()?;
 if expected.block {fs::write(fixture.join("started"),process::id().to_string())?;thread::sleep(Duration::from_secs(30));fs::write(fixture.join("continued"),"unexpected continuation")?;}
 process::exit(expected.exit)
}
