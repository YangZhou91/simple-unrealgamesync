// Test-only CLI fixture: no network or subprocesses.
use serde::Deserialize;
use std::{fs,io::{self,Write},process,thread,time::Duration};
#[derive(Deserialize)]
struct FileCreation { path: String, content: String }
#[derive(Deserialize)]
struct Invocation {args:Vec<String>,#[serde(default)]stdout:String,#[serde(default)]stderr:String,#[serde(default)]exit:i32,#[serde(default)]block:bool,#[serde(default)]creates:Vec<FileCreation>}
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
 // Native dependency simulation: create only missing fixture-local files.
 // Never overwrite an existing file, traverse parent components, or follow a
 // symbolic link to another workspace.
 for creation in &expected.creates {
  use std::path::{Component,Path};
  let relative=Path::new(&creation.path);
  if !relative.components().all(|c|matches!(c,Component::Normal(_))) || relative.as_os_str().is_empty(){return Err("unsafe fixture creation path".into());}
  let mut dest=cwd.clone();
  for component in relative.components(){
   dest.push(component);
   if fs::symlink_metadata(&dest).map(|m|m.file_type().is_symlink()).unwrap_or(false){return Err("fixture symlink rejected".into());}
  }
  fs::create_dir_all(dest.parent().ok_or("missing fixture parent")?)?;
  fs::OpenOptions::new().write(true).create_new(true).open(dest)?.write_all(creation.content.as_bytes())?;
 }
 fs::write(index_path,(index+1).to_string())?;
 print!("{}",expected.stdout);eprint!("{}",expected.stderr);io::stdout().flush()?;io::stderr().flush()?;
 if expected.block {fs::write(fixture.join("started"),process::id().to_string())?;thread::sleep(Duration::from_secs(30));fs::write(fixture.join("continued"),"unexpected continuation")?;}
 process::exit(expected.exit)
}
