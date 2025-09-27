mod tree;

use crate::tree::{Settings, TreeNode};
use clap::Parser;
use std::io;

#[derive(Parser, Debug)]
struct Cli {
    pub path: String,
}

fn main() -> io::Result<()> {
    let params = Cli::parse();
    let setts = Settings { sha: false };

    let mut root = TreeNode::from_file_path(setts, &params.path)?;

    for node in root.bfs() {
        println!("{:?}", node.path());
    }

    let root_size = root.size();
    let mut acc = root_size;
    let mut acc_unit = "B";

    for (value, unit) in [(1, "B"), (1_024, "KB"), (1_024, "MB"), (1_024, "G")] {
        let tmp = acc / value;

        if tmp <= 0 {
            break;
        }

        acc = tmp;
        acc_unit = unit;
    }

    println!("{:?}: {} {}", root.path(), acc, acc_unit);

    Ok(())
}
