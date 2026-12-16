//! Run only the diagram-canvas 1.8.0 release bundle and only on files we generated.
//! Exporting a user's existing canvas directory would embed unrelated diagrams in HTML.
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::Command;

const SHA256: &str = "171af7fc88af37844a41d03df4a3d291f9ed72494e19a57f53deb340eac310b4";

pub(super) fn render(
    bundle: &str,
    out: &Path,
    view: &str,
    compare: Option<&str>,
    write: impl FnOnce(&Path) -> Result<()>,
) -> Result<()> {
    let code = fs::read(bundle).with_context(|| format!("read {bundle}"))?;
    let mut digest = String::new();
    for byte in Sha256::digest(&code) {
        write!(&mut digest, "{byte:02x}")?;
    }
    ensure!(
        digest == SHA256,
        "--canvas requires the diagram-canvas 1.8.0 release canvas.js (SHA-256 {SHA256})"
    );

    let dir = std::env::temp_dir().join(format!("threatmap-diagram-{}", std::process::id()));
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder
        .create(&dir)
        .with_context(|| format!("create {}", dir.display()))?;
    let result = (|| -> Result<()> {
        write(&dir)?;
        fs::write(dir.join("canvas.mjs"), code)?;
        let svg = out.extension().is_some_and(|ext| ext == "svg");
        let file = if svg { "diagram.svg" } else { "diagram.html" };
        let mut node = Command::new("node");
        node.current_dir(&dir)
            .args(["canvas.mjs", "export", ".", "--out", file]);
        if svg {
            node.args(["--diagram", view]);
            if let Some(before) = compare {
                node.args(["--compare", before]);
            }
        }
        let output = node.output().context("run diagram-canvas with Node 22+")?;
        ensure!(
            output.status.success(),
            "diagram-canvas export failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let bytes = fs::read(dir.join(file))?;
        fs::File::create_new(out)
            .with_context(|| format!("create {}", out.display()))?
            .write_all(&bytes)?;
        Ok(())
    })();
    let clean = fs::remove_dir_all(&dir);
    result?;
    clean.context("remove temporary diagram files")
}
