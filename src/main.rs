mod object;
use std::any::Any;
use std::cmp::Ordering;
use std::io::Cursor;
use crate::object::{Object};
#[allow(unused_imports)]
use std::env;
use std::ffi::CStr;
use std::fmt::Debug;
#[allow(unused_imports)]
use std::fs;
use std::io::BufRead;
use std::io::BufReader;
use std::io::Read;
use std::io::Write;
// use std::os::unix::fs::PermissionsExt;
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
    },
    WriteTree,
    CommitTree {
        #[clap(short = 'm')]
        message : String,
        #[clap(short = 'p')]
        parent_hash : Option<String>,
        tree_hash : String
    },
    Clone {
        repository : String,
        directory : Option<String>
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
    Tree,
    Commit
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

    Command::WriteTree => {

        fn mode_string(meta: &fs::Metadata) -> &'static str {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if meta.is_dir() {
                    "40000"
                } else if (meta.permissions().mode() & 0o111) != 0 {
                    "100755"
                } else {
                    "100644"
                }
            }

            #[cfg(not(unix))]
            {
                // On Windows: no execute bits exist — assume regular file or dir
                if meta.is_dir() {
                    "40000"
                } else {
                    "100644"
                }
            }
        }
        fn write_tree(path:&Path) -> anyhow::Result<Option<[u8;20]>>{
            let mut dir = fs::read_dir(path).with_context(|| format!("open directory {}",path.display()))?;
            let mut entries = Vec::new();

            while let Some(entry) = dir.next() {
                let entry = entry.with_context(|| format!("bad directory entry in {}",path.display()))?;
                let name = entry.file_name();
                let meta = entry.metadata().context("metadata for directory entry")?;
                entries.push((entry,name,meta));
            }

            entries.sort_unstable_by(|a,b| {
                let afn = &a.1;
                let afn = afn.as_encoded_bytes();
                let bfn = &b.1;
                let bfn = bfn.as_encoded_bytes();
                let common_len = std::cmp::min(afn.len(),bfn.len());
                match afn[..common_len].cmp(&bfn[..common_len]) {
                    Ordering::Equal => {}
                    o => return o
                }

                if afn.len() == bfn.len() {
                    return Ordering::Equal;
                }

                let c1 = if let Some(c) = afn.get(common_len).copied() {
                    Some(c)
                } else if a.2.is_dir() {
                    Some(b'/')
                } else {
                    None
                };

                let c2 = if let Some(c) = bfn.get(common_len).copied() {
                    Some(c)
                } else if b.2.is_dir() {
                    Some(b'/')
                } else {
                    None
                };

                c1.cmp(&c2)
            });

            let mut tree_object = Vec::new();
            for (entry ,file_name,meta) in entries {
                if file_name == ".git" {
                    continue;
                } 
                let mode = mode_string(&meta);
                let path = entry.path();
                let hash = if meta.is_dir(){
                    let Some(hash) = write_tree(&path)? else {
                        continue;
                    };
                    hash
                } else {
                    let tmp = "temporary";
                    let hash = Object::blob_from_file(&path).context("open blob input file")?.write(std::fs::File::create(tmp).context("construct temporary file for blob")?).context("stream file into blob")?;
                    let hash_hex = hex::encode(hash);
                    fs::create_dir_all(format!(".git/objects/{}/",&hash_hex[..2])).context("create subdir of .git/objects")?;

                    std::fs::rename(
                        tmp,
                        format!(".git/objects/{}/{}",&hash_hex[..2],&hash_hex[2..]),
                    )
                    .context("move blob file  into .git/objects")?;

                    hash
                };

                tree_object.extend(mode.as_bytes());
                tree_object.push(b' ');
                tree_object.extend(file_name.as_encoded_bytes());
                tree_object.push(0);
                tree_object.extend(hash);
            }

            if tree_object.is_empty() {
                Ok(None)
            } else {
                let tmp = "temporary";
                let hash = Object{
                    kind: Kind::Tree,
                    expected_size: tree_object.len() as u64,
                    reader: Cursor::new(tree_object)
                }.write(std::fs::File::create(tmp).context("construct temporary file for tree")?).context("write tree object")?;
                let hash_hex = hex::encode(&hash);
                fs::create_dir_all(format!(".git/objects/{}/",&hash_hex[..2])).context("create subdir of .git/objects")?;
                std::fs::rename(tmp, format!(".git/objects/{}/{}",&hash_hex[..2],&hash_hex[2..])).context("move tree file into .git/objects")?;
                Ok(Some(hash))
            }

        }  

        fn invoke() ->  anyhow::Result<()>{
            let Some(hash) = write_tree(Path::new(".")).context("construct root tree object")? else {
                anyhow::bail!("asked to make tree object for empty tree");
            };
            println!("{}",hex::encode(hash));

            Ok(())
        }

        invoke();
    },
    Command::CommitTree { message, parent_hash, tree_hash } => {
        fn invoke(
            message: String ,
            tree_hash: String,
            parent_hash: Option<String>
        ) -> anyhow::Result<()> {
            let mut commit = String::new();
            use std::fmt::Write as FmtWrite;
            writeln!(commit, "tree {}",tree_hash)?;

            if let Some(parent_hash) = parent_hash {
                writeln!(commit , "parent {parent_hash}")?;
            }

            writeln!(
                commit,
                "author Jon Gjengset <jon@thesquareplanet.com> 1709990458 +0100"
            )?;

            writeln!(
                commit,
                "commiter Jon Gjengset<jon@thesquareplanet.com> 1709990458 +0100"
            )?;

            writeln!(commit, "")?;
            writeln!(commit,"{message}")?;
            let tmp = "temporary";
            let hash = Object::<Cursor<Vec<u8>>> {
                kind: Kind::Commit,
                expected_size: commit.len() as u64,
                reader: Cursor::new(commit.into_bytes()),
            }  .write(std::fs::File::create(tmp).context("construct temporary file for commit")?)?;

    let hash_hex = hex::encode(&hash);

    // Move the file into .git/objects/<first2>/<rest>
    fs::create_dir_all(format!(".git/objects/{}/", &hash_hex[..2]))
        .context("create subdir of .git/objects")?;
    fs::rename(
        tmp,
        format!(".git/objects/{}/{}", &hash_hex[..2], &hash_hex[2..]),
    )
    .context("move commit file into .git/objects")?;

    println!("{}", hash_hex);
    Ok(())
        }

        invoke(message, tree_hash, parent_hash)?;
    },

    Command::Clone { repository, directory } => {
        fn invoke(repository: String, directory: Option<String>) -> anyhow::Result<()> {
            let url = if repository.starts_with("https://") || repository.starts_with("http://") {
                repository
            } else {
                format!("https://{repository}")
            };

            let output_dir = if let Some(dir) = directory {
                dir
            } else {
                let repo_name = url
                    .rsplit('/')
                    .next()
                    .and_then(|s| s.strip_suffix(".git"))
                    .unwrap_or("repository");
                repo_name.to_string()
            };

            println!("Cloning from {url} into {output_dir}");

            let status = std::process::Command::new("git")
                .args(&["clone", &url, &output_dir])
                .status()
                .context("invoke git clone")?;

            anyhow::ensure!(status.success(), "git clone failed");

            Ok(())
        }

        invoke(repository, directory)?;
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

impl<R: Read> Object<R> {
    /// Write this object to `writer` (zlib-compressed), compute and return the SHA-1 hash.
    pub fn write<W: Write>(mut self, writer: W) -> anyhow::Result<[u8;20]> {
        let writer = ZlibEncoder::new(writer, Compression::default());
        let mut writer = HashWriter {
            writer,
            hasher: Sha1::new(),
        };

        let kind_str = match self.kind {
            Kind::Blob => "blob",
            Kind::Tree => "tree",
            Kind::Commit => "commit"
        };

        write!(writer, "{} ", kind_str)
            .context("write object header kind")?;
        write!(writer, "{}\0", self.expected_size)
            .context("write object header size")?;

        std::io::copy(&mut self.reader, &mut writer)
            .context("stream object contents into encoder")?;

        let _ = writer.writer.finish().context("finish zlib encoder")?;
        let hash = writer.hasher.finalize();
        let mut hash_arr = [0u8; 20];
        hash_arr.copy_from_slice(&hash);
        Ok(hash_arr)
    }
}