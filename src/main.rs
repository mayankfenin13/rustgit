#[allow(unused_imports)]
use std::env;
use std::ffi::CStr;
#[allow(unused_imports)]
use std::fs;
use std::io::BufRead;
use std::io::BufReader;
use std::io::Read;
use std::io::Write;
use clap::{Parser,Subcommand};
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use sha1::{Digest,Sha1};
use anyhow::Context;
use flate2::Compression;
use std::path::Path;
use hex;
use std::path::PathBuf;


#[derive(Debug,Subcommand)]
enum Command {
    Init,
    CatFile {
        #[clap(short ='p')]
        pretty_print : bool,
        object_hash : String
    },
    HashObject {
        #[clap(short = 'w')]
        write:bool,
        file:PathBuf
    },
    LsTree {
        #[clap(long)]
        name_only : bool,
        tree_hash : String
    }
}

#[derive(Parser)]
#[command(version,about,long_about=None)]
struct Args {
    #[command(subcommand)]
    command: Command
}



enum Kind {
    Blob,
    Tree
}

fn main() -> anyhow::Result<()> {
    let args = Args::parse();
    // println!("Logs will appear here");

    match args.command {
        // init command 
        Command::Init => {
            fs::create_dir(".git").unwrap();
            fs::create_dir(".git/objects").unwrap();
            fs::create_dir(".git/refs").unwrap();
            fs::write(".git/HEAD","ref: refs/heads/main\n").unwrap();
            println!("Initialised Git Repository")
        }

        // cat-file -p object-hash
        Command::CatFile {
            pretty_print,
            object_hash,
        }=> {
            anyhow::ensure!(
                pretty_print,
                "mode must be given without -p , and we don't support mode"
            );

            // Opening the File from .git/objects => it's in the form .git/objects and the next directory 
            // is the first two letters of the hash and the last one is the rest letters of the object-hash
            let f = fs::File::open(format!(
                ".git/objects/{}/{}",
                &object_hash[..2],
                &object_hash[2..]
            )).context("open in .git/objects")?;

            //Git stores its files in a zlibcoded fashion so to decode them using zlibdecoder here and
            //BufReader is there to read efficiently
            let z = ZlibDecoder::new(f);
            let mut z = BufReader::new(z);
            let mut buf: Vec<u8> = Vec::new();
            //Cursor reads until the /0 occurs and remain there and store it in the buf vector
            z.read_until(0, &mut buf).context("read header from .git/objects")?;

            // Extracting the header part
            let header = String::from_utf8_lossy(&buf);
            
            //Eg:- header = blob 16\0Hello World
            let Some((kind,size)) = header.split_once(' ') else {
                anyhow::bail!(
                    ".git/objects file header did not start with a known type:"
                );
            };

            let kind = match kind {
                "blob" => Kind::Blob,
                _ => anyhow::bail!("we do not yet know how to print a '{kind}'"),
            };
            
            // Trimming out the last zero 
            let size = size.trim_matches(char::from(0)).trim().parse::<usize>()
    .context(".git/objects file header has invalid size")?;

            buf.clear();
            buf.resize(size,0);
            // Now reading the exact string leftout
            z.read_exact(&mut buf[..]).context("read true contents of .git/objects file")?;

            let n = z.read(&mut [0]).context("validate EOF in .git/objects file")?;

            anyhow::ensure!(n == 0, ".git/object file had {n} trailing bytes");

            // For printing out
            let stdout = std::io::stdout();
            let mut stdout = stdout.lock();

            match kind {
                Kind::Blob => stdout
                    .write_all(&buf)
                    .context("write object contents to stdout")?,
                _ => println!("Others not allowed")
            }
        },
        Command::HashObject { write, file } =>{
          fn write_blob<W:Write>(file:&Path,writer:W)->anyhow::Result<String>{
                let stat = std::fs::metadata(&file).with_context(|| format!("stat {}",file.display()))?;
                let writer = ZlibEncoder::new(writer,Compression::default());
                let mut writer = HashWriter {
                    writer,
                    hasher: Sha1::new()
                };
                write!(writer,"blob ")?;
                write!(writer,"{}\0",stat.len())?;
                let mut file = std::fs::File::open(&file)
                    .with_context(|| format!("open {}",file.display()))?;

                std::io::copy(&mut file,&mut writer).context("stream file into blob")?;
                let _ = writer.writer.finish()?;
                let hash = writer.hasher.finalize();
                Ok(hex::encode(hash))
           }   

            let hash = if write {
            let tmp = "temporary";
            let hash = write_blob(
                &file,
                std::fs::File::create(tmp).context("construct temporary file for blob")?,
            ).context("write out blob object")?;

            fs::create_dir_all(format!(".git/objects/{}/",&hash[..2])).context("create subdir of .git/objects")?;
            std::fs::rename(tmp,format!(".git/objects/{}/{}",&hash[..2],&hash[2..])).context("move blob file into .git/objects")?;
            hash
           } else {
             write_blob(&file,std::io::sink()).context("write out blob object")?
           };

           println!("{hash}");
        },
        Command::LsTree { name_only, tree_hash } => {
            fn invoke(name_only :bool , tree_hash: &str) -> anyhow :: Result<()> {
                let f = std::fs::File::open(format!(".git/objects/{}/{}",&tree_hash[..2],&tree_hash[2..])).context("open in .git/objects")?;
                let z = ZlibDecoder::new(f);
                let mut z = BufReader::new(z);
                let mut buf = Vec::new();
                z.read_until(0,&mut buf).context("read header from .git/objects")?;
                
                      // Extracting the header part
                let header = String::from_utf8_lossy(&buf);
                
                //Eg:- header = blob 16\0Hello World
                let Some((kind,size)) = header.split_once(' ') else {
                    anyhow::bail!(
                        ".git/objects file header did not start with a known type:"
                    );
                };

                let kind = match kind {
                    "blob" => Kind::Blob,
                    "tree" => Kind::Tree,
                    _ => anyhow::bail!("we do not yet know how to print a '{kind}'"),
                };

            // Trimming out the last zero 
                let size = size.trim_matches(char::from(0)).trim().parse::<usize>()
        .context(".git/objects file header has invalid size")?;
                
                let mut z = z.take( size as u64);
            
                match kind{
                   Kind::Tree => {
                    let mut buf = Vec::new();
                    let mut hashbuf = [0;20];
                    let stdout = std::io::stdout();

                    let mut stdout = stdout.lock();

                    loop {
                        buf.clear();
                        let n = z.read_until(0,&mut buf).context("read next tree object entry")?;

                        if n == 0 {
                            break;
                        }

                        z.read_exact(&mut hashbuf[..]).context("read tree entry object hash")?;

                        let mode_and_name = CStr::from_bytes_with_nul(&buf).context("invalid tree entry")?;

                        let mut bits = mode_and_name.to_bytes().splitn(2,|&b| b== b' ');
                        let mode = bits.next().expect("split always yields once");
                        let name = bits.next().ok_or_else(|| anyhow::anyhow!("tree entry has no file name"))?;

                        if name_only {
                            stdout.write_all(name).context("write tree entry name to stdout")?;
                        } else {
                            let mode = std::str::from_utf8(mode).context("mode is always valid utf-8")?;
                            let hash = hex::encode(&hashbuf);
                            write!(stdout,"{mode:0>6} {hash} ").context("write tree entry meta to stdout")?;
                            stdout.write_all(name).context("write tree entry name to stdout")?;

                        }

                        writeln!(stdout,"").context("write newline to stdout")?;
                   } 
                }

                   _ => anyhow::bail!("dont know how to handle this")


                    
                }
                Ok(())
                

        }
        invoke(name_only,&tree_hash)?;
    }
}

    Ok(())
}


struct HashWriter<W> {
    writer : W,
    hasher : Sha1,
}

impl<W : Write> Write for HashWriter<W>
 {
    fn write(&mut self,buf:&[u8]) -> std::io::Result<usize> {
        let n = self.writer.write(buf)?;
        self.hasher.update(&buf[..n]);
        Ok(n)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.writer.flush()
    }
}