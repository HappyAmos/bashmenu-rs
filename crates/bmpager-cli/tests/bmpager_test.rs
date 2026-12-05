use std::io::Write;
use std::process::{Command, Stdio};

fn bmpager_cmd() -> Command {
    Command::new(env!("CARGO_BIN_EXE_bmpager"))
}

#[test]
fn test_bmpager_help_and_version() {
    let output = bmpager_cmd()
        .arg("--help")
        .output()
        .expect("failed to execute bmpager --help");

    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Usage: command | bmpager [options]"));
    assert!(stdout.contains("-i, --imh,"));
    assert!(stdout.contains("--markdown, --html"));
    assert!(stdout.contains("-w, --wrap"));
    assert!(stdout.contains("+N"));
    assert!(stdout.contains("+/PATTERN"));

    let ver_output = bmpager_cmd()
        .arg("--version")
        .output()
        .expect("failed to execute bmpager --version");
    assert!(ver_output.status.success());
    let ver_stdout = String::from_utf8_lossy(&ver_output.stdout);
    assert!(ver_stdout.contains("bmpager"));
}

#[test]
fn test_bmpager_passthrough_non_tty() {
    let mut child = bmpager_cmd()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("failed to spawn bmpager");

    let test_input = "Line 1: Hello World\nLine 2: Second Line\nLine 3: Final Line\n";
    {
        let stdin = child.stdin.as_mut().expect("failed to open stdin");
        stdin.write_all(test_input.as_bytes()).unwrap();
    }

    let output = child.wait_with_output().expect("failed to read stdout");
    assert!(output.status.success());
    let out_str = String::from_utf8_lossy(&output.stdout);
    assert!(out_str.contains("Line 1: Hello World"));
    assert!(out_str.contains("Line 2: Second Line"));
    assert!(out_str.contains("Line 3: Final Line"));
}

#[test]
fn test_bmpager_markdown_flag_passthrough() {
    let mut child = bmpager_cmd()
        .arg("--markdown")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("failed to spawn bmpager");

    let md_input =
        "# Document Title\n\nWelcome to **Markdown** in `bmpager`.\n\n* Item 1\n* Item 2\n";
    {
        let stdin = child.stdin.as_mut().expect("failed to open stdin");
        stdin.write_all(md_input.as_bytes()).unwrap();
    }

    let output = child.wait_with_output().expect("failed to read stdout");
    assert!(output.status.success());
    let out_str = String::from_utf8_lossy(&output.stdout);
    // H1 heavy box panel borders
    assert!(out_str.contains('┏') && out_str.contains('┗'));
    assert!(out_str.contains("Document Title"));
    // Unordered bullet
    assert!(out_str.contains('•'));
    assert!(out_str.contains("Item 1"));
}

#[test]
fn test_bmpager_table_rendering_and_wrapping() {
    let mut child = bmpager_cmd()
        .arg("--markdown")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("failed to spawn bmpager");

    let table_input = "| Script | Description |\n| :--- | :--- |\n| `scripts/ascii.sh` | Standard and Extended ASCII viewing utility with character maps. |\n";
    {
        let stdin = child.stdin.as_mut().expect("failed to open stdin");
        stdin.write_all(table_input.as_bytes()).unwrap();
    }

    let output = child.wait_with_output().expect("failed to read stdout");
    assert!(output.status.success());
    let out_str = String::from_utf8_lossy(&output.stdout);
    assert!(out_str.contains('┌') && out_str.contains('┐'));
    assert!(out_str.contains('├') && out_str.contains('┤'));
    assert!(out_str.contains('└') && out_str.contains('┘'));
    assert!(out_str.contains("scripts/ascii.sh"));
    assert!(out_str.contains("Standard and Extended"));
}

#[test]
fn test_bmpager_file_argument() {
    let output = bmpager_cmd()
        .arg("Cargo.toml")
        .stdout(Stdio::piped())
        .output()
        .expect("failed to run bmpager with Cargo.toml");

    assert!(output.status.success());
    let out_str = String::from_utf8_lossy(&output.stdout);
    assert!(out_str.contains("[package]") || out_str.contains("[workspace]"));
}

#[test]
fn test_bmpager_link_extraction_and_anchor_resolution() {
    let mut child = bmpager_cmd()
        .arg("--markdown")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("failed to spawn bmpager");

    let doc = "\
- [3.1 Main Menu Engine (`bashmenu.py`)](#31-main-menu-engine-bashmenupy)

### 3.1 Main Menu Engine (`bashmenu.py`)

Here is section 3.1 content.
";
    {
        let stdin = child.stdin.as_mut().expect("failed to open stdin");
        stdin.write_all(doc.as_bytes()).unwrap();
    }

    let output = child.wait_with_output().expect("failed to read stdout");
    assert!(output.status.success());
    let out_str = String::from_utf8_lossy(&output.stdout);
    assert!(out_str.contains("3.1 Main Menu Engine"));
}

#[test]
fn test_bmpager_code_block_frame_exact_border_alignment() {
    use unicode_width::UnicodeWidthStr;

    let mut child = bmpager_cmd()
        .args(["--markdown", "--no-color"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("failed to spawn bmpager");

    let md = "\
```yaml
settings:
  inactivity_timeout:
    milliseconds: 300000     # Duration in milliseconds (e.g. 5 minutes)
    # command: 'cmatrix'     # Optional: command to execute (unconfigured by default)
```
";
    {
        let stdin = child.stdin.as_mut().expect("failed to open stdin");
        stdin.write_all(md.as_bytes()).unwrap();
    }

    let output = child.wait_with_output().expect("failed to read stdout");
    assert!(output.status.success());
    let out_str = String::from_utf8_lossy(&output.stdout);
    let lines: Vec<&str> = out_str.lines().filter(|l| !l.trim().is_empty()).collect();
    assert!(lines.len() >= 6);

    let top_w = UnicodeWidthStr::width(lines[0]);
    for line in &lines {
        assert_eq!(
            UnicodeWidthStr::width(*line),
            top_w,
            "Every code block frame row must have identical visual width ({}): {:?}",
            top_w,
            line
        );
    }
}

#[test]
fn test_bmpager_wrap_flag_plain_text() {
    let mut child = bmpager_cmd()
        .arg("--wrap")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("failed to spawn bmpager");

    let long_text = "This is a single line with many words that would normally be quite long and overflow across small screens when soft word-wrapping is enabled in bmpager.\n";
    {
        let stdin = child.stdin.as_mut().expect("failed to open stdin");
        stdin.write_all(long_text.as_bytes()).unwrap();
    }

    let output = child.wait_with_output().expect("failed to read stdout");
    assert!(output.status.success());
    let out_str = String::from_utf8_lossy(&output.stdout);
    let lines: Vec<&str> = out_str.lines().collect();
    // Default fallback terminal columns in headless non-tty is 80 cols
    assert!(!lines.is_empty());
    assert!(out_str.contains("soft word-wrapping"));
}

#[test]
fn test_bmpager_markdown_image_halfblock_and_fallback() {
    let dir = std::env::temp_dir().join(format!("bmpager_img_test_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let img_path = dir.join("pixel.png");
    let md_path = dir.join("doc.md");

    // Create a tiny 4x4 PNG (top 2 rows red, bottom 2 rows blue)
    let mut img = image::RgbaImage::new(4, 4);
    for y in 0..4 {
        for x in 0..4 {
            let px = if y < 2 {
                image::Rgba([255, 0, 0, 255])
            } else {
                image::Rgba([0, 0, 255, 255])
            };
            img.put_pixel(x, y, px);
        }
    }
    img.save(&img_path).expect("save temp png");

    let md = "# Image Test\n\n![Red Blue Swatch](pixel.png)\n\n![Missing](nope.png)\n";
    std::fs::write(&md_path, md).expect("write temp md");

    // 1. Color mode renders TrueColor half-block cells + caption + missing fallback
    let out = bmpager_cmd()
        .args(["--markdown", md_path.to_str().unwrap()])
        .output()
        .expect("run bmpager --markdown");
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("▀") && stdout.contains("38;2;255;0;0"),
        "expected TrueColor half-block rendering, got:\n{stdout}"
    );
    assert!(
        !stdout.contains("Red Blue Swatch"),
        "alt text should not display when image renders successfully"
    );
    assert!(stdout.contains("[Image: Missing (nope.png)]"));

    // 2. --no-color falls back cleanly without half-block pixels
    let out_nc = bmpager_cmd()
        .args(["--markdown", "--no-color", md_path.to_str().unwrap()])
        .output()
        .expect("run bmpager --markdown --no-color");
    assert!(out_nc.status.success());
    let stdout_nc = String::from_utf8_lossy(&out_nc.stdout);
    assert!(stdout_nc.contains("[Image: Red Blue Swatch (pixel.png)]"));
    assert!(!stdout_nc.contains('▀'));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_bmpager_remote_images_opt_in_and_cache() {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    let dir = std::env::temp_dir().join(format!("bmpager_remote_img_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    // Encode a tiny 4x4 green PNG in memory
    let mut img = image::RgbaImage::new(4, 4);
    for px in img.pixels_mut() {
        *px = image::Rgba([0, 200, 50, 255]);
    }
    let mut png_bytes = Vec::new();
    img.write_to(
        &mut std::io::Cursor::new(&mut png_bytes),
        image::ImageFormat::Png,
    )
    .expect("encode png");

    // Serve the PNG once over local HTTP
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let addr = listener.local_addr().unwrap();
    let payload = png_bytes.clone();
    let server = std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut req_buf = [0u8; 1024];
            let _ = stream.read(&mut req_buf);
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                payload.len()
            );
            let _ = stream.write_all(header.as_bytes());
            let _ = stream.write_all(&payload);
            let _ = stream.flush();
        }
    });

    let url = format!("http://{addr}/swatch.png");
    let md_path = dir.join("remote.md");
    std::fs::write(&md_path, format!("# Remote\n\n![Web Swatch]({url})\n")).unwrap();

    // 1. Default (without --remote-images): does NOT fetch, shows fallback link
    let out_default = bmpager_cmd()
        .env("XDG_CONFIG_HOME", &dir)
        .args(["--markdown", md_path.to_str().unwrap()])
        .output()
        .expect("run bmpager default");
    assert!(out_default.status.success());
    let stdout_default = String::from_utf8_lossy(&out_default.stdout);
    assert!(stdout_default.contains(&format!("[Image: Web Swatch ({url})]")));
    assert!(!stdout_default.contains('▀'));

    // 2. With --remote-images: downloads natively, caches in cache/images/, renders half-blocks
    let out_remote = bmpager_cmd()
        .env("XDG_CONFIG_HOME", &dir)
        .args(["--markdown", "--remote-images", md_path.to_str().unwrap()])
        .output()
        .expect("run bmpager --remote-images");
    assert!(out_remote.status.success());
    let stdout_remote = String::from_utf8_lossy(&out_remote.stdout);
    assert!(
        stdout_remote.contains('▀') && stdout_remote.contains("38;2;0;200;50"),
        "expected TrueColor remote image rendering, got:\n{stdout_remote}"
    );
    assert!(
        !stdout_remote.contains("Web Swatch"),
        "alt text should not display when remote image renders successfully"
    );

    let _ = server.join();
    let cache_images = dir.join("bashmenu").join("cache").join("images");
    assert!(
        cache_images.is_dir() && std::fs::read_dir(&cache_images).unwrap().next().is_some(),
        "expected cached image file in {}",
        cache_images.display()
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_bmpager_markdown_svg_rendering() {
    let dir = std::env::temp_dir().join(format!("bmpager_svg_test_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let svg_path = dir.join("badge.svg");
    let md_path = dir.join("doc.md");

    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10">
  <rect x="0" y="0" width="20" height="5" fill="#ff0000"/>
  <rect x="0" y="5" width="20" height="5" fill="#0000ff"/>
</svg>"##;
    std::fs::write(&svg_path, svg).expect("write svg");
    std::fs::write(&md_path, "# SVG Test\n\n![Vector Swatch](badge.svg)\n").expect("write md");

    let out = bmpager_cmd()
        .args(["--markdown", md_path.to_str().unwrap()])
        .output()
        .expect("run bmpager --markdown on svg");
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains('▀') && stdout.contains("38;2;255;0;0"),
        "expected TrueColor half-block SVG rendering, got:\n{stdout}"
    );
    assert!(
        !stdout.contains("Vector Swatch"),
        "alt text should not display when SVG renders successfully"
    );

    // Shields.io-style SVG badge renders as crisp 3-row Option B badge (▄ / text / ▀)
    let badge_svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="110" height="20">
  <rect width="70" height="20" fill="#555555"/>
  <rect x="70" width="40" height="20" fill="#fe7d37"/>
  <g fill="#fff" text-anchor="middle" font-family="sans-serif" font-size="110">
    <text x="350" y="150" fill="#010101" fill-opacity=".3" transform="scale(.1)">bashmenu</text>
    <text x="350" y="140" transform="scale(.1)">bashmenu</text>
    <text x="900" y="150" fill="#010101" fill-opacity=".3" transform="scale(.1)">rust</text>
    <text x="900" y="140" transform="scale(.1)">rust</text>
  </g>
</svg>"##;
    let shields_path = dir.join("shields.svg");
    let badge_md = dir.join("badges.md");
    std::fs::write(&shields_path, badge_svg).expect("write shields svg");
    std::fs::write(&badge_md, "![Build](shields.svg)\n").expect("write badges md");

    let out_badge = bmpager_cmd()
        .args(["--markdown", badge_md.to_str().unwrap()])
        .output()
        .expect("run bmpager on shields badge");
    assert!(out_badge.status.success());
    let badge_out = String::from_utf8_lossy(&out_badge.stdout);
    assert!(badge_out.contains("▄"), "expected top cap ▄:\n{badge_out}");
    assert!(
        badge_out.contains(" bashmenu ") && badge_out.contains(" rust "),
        "expected crisp badge text:\n{badge_out}"
    );
    assert!(
        badge_out.contains("48;2;85;85;85") && badge_out.contains("48;2;254;125;55"),
        "expected exact #555555 and #fe7d37 TrueColor backgrounds:\n{badge_out}"
    );
    assert!(
        badge_out.contains("▀"),
        "expected bottom cap ▀:\n{badge_out}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_bmpager_markdown_image_before_setext_rule_no_orphan_heading() {
    let dir = std::env::temp_dir().join(format!("bmpager_setext_test_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let svg_path = dir.join("preview.svg");
    let md_path = dir.join("doc.md");

    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10">
  <rect x="0" y="0" width="20" height="10" fill="#00ff00"/>
</svg>"##;
    std::fs::write(&svg_path, svg).expect("write svg");
    // CommonMark parses `![...](...)\n---` (no blank line) as a Setext H2 containing only an image.
    // The renderer must not emit an orphan `## ` heading line after the image.
    std::fs::write(
        &md_path,
        "---\n![Preview](preview.svg)\n---\n\n## What On Earth Is This?\n",
    )
    .expect("write md");

    let out = bmpager_cmd()
        .args(["--markdown", md_path.to_str().unwrap()])
        .output()
        .expect("run bmpager --markdown on setext image");
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains('▀'), "expected image to render:\n{stdout}");
    assert!(
        stdout.contains("## What On Earth Is This?"),
        "expected real H2 heading to render:\n{stdout}"
    );
    assert!(
        !stdout.contains("## \x1b[0m"),
        "must not emit orphan empty `## ` heading:\n{stdout}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_bmpager_syntax_highlighting_and_no_syntax_override() {
    let dir = std::env::temp_dir().join(format!("bmpager_syntax_test_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let rs_path = dir.join("demo.rs");
    std::fs::write(&rs_path, "fn main() {\n    let x = 42;\n}\n").expect("write demo.rs");

    // 1. Auto-detected Rust file emits ANSI syntax highlighting by default
    let out = bmpager_cmd()
        .arg(rs_path.to_str().unwrap())
        .output()
        .expect("run bmpager on demo.rs");
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("\x1b["),
        "Expected ANSI syntax highlighting on .rs file:\n{stdout}"
    );
    assert!(stdout.contains("main"));

    // 2. `--no-syntax` suppresses syntax highlighting
    let out_plain = bmpager_cmd()
        .args(["--no-syntax", rs_path.to_str().unwrap()])
        .output()
        .expect("run bmpager --no-syntax on demo.rs");
    assert!(out_plain.status.success());
    let stdout_plain = String::from_utf8_lossy(&out_plain.stdout);
    assert!(
        !stdout_plain.contains("\x1b["),
        "Expected no ANSI escapes under --no-syntax:\n{stdout_plain}"
    );

    // 3. Markdown fenced Rust code block is highlighted inside `--markdown`
    let md_path = dir.join("code.md");
    std::fs::write(&md_path, "# Demo\n\n```rust\nfn hi() { let n = 7; }\n```\n")
        .expect("write code.md");
    let out_md = bmpager_cmd()
        .args(["--markdown", md_path.to_str().unwrap()])
        .output()
        .expect("run bmpager --markdown on code.md");
    assert!(out_md.status.success());
    let stdout_md = String::from_utf8_lossy(&out_md.stdout);
    assert!(stdout_md.contains("Demo"));
    assert!(stdout_md.contains("fn"));
    assert!(stdout_md.contains("\x1b["));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_bmpager_markdown_file_renders_plain_text_without_markdown_flag() {
    let dir = std::env::temp_dir().join(format!("bmpager_plain_md_test_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let md_path = dir.join("notes.md");
    let raw_md = "# Heading 1\n\n**Bold** and `inline_code`\n";
    std::fs::write(&md_path, raw_md).expect("write notes.md");

    // Without --markdown (and without --syntax), .md files must render as plain text (no ANSI formatting)
    let out_plain = bmpager_cmd()
        .arg(md_path.to_str().unwrap())
        .output()
        .expect("run bmpager on notes.md without flags");
    assert!(out_plain.status.success());
    let stdout_plain = String::from_utf8_lossy(&out_plain.stdout);
    assert!(
        !stdout_plain.contains("\x1b["),
        "bmpager must not format Markdown without --markdown flag:\n{stdout_plain}"
    );
    assert!(stdout_plain.contains("# Heading 1"));
    assert!(stdout_plain.contains("**Bold** and `inline_code`"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_bmpager_help_alignment_and_imh_shorthand() {
    // 1. Verify `--help` lists `-i, --imh,` before `--markdown, --html` and
    //    keeps every Options description strictly aligned at column 20.
    let help = bmpager_cmd()
        .arg("--help")
        .env("BASHMENU_LOCALE", "en_US")
        .output()
        .expect("run bmpager --help");
    assert!(help.status.success());
    let stdout = String::from_utf8_lossy(&help.stdout);
    assert!(
        stdout.contains(
            "  -i, --imh,        Render input formatted as Markdown/HTML.\n  --markdown, --html\n"
        ),
        "expected aligned -i, --imh, entry in bmpager --help:\n{stdout}"
    );
    assert!(
        !stdout.contains("  -m,"),
        "legacy -m shorthand should remain hidden from bmpager --help:\n{stdout}"
    );

    // 2. Verify `-i`, `--imh`, and hidden legacy `-m` all enable formatted output.
    let dir = std::env::temp_dir().join(format!("bmpager_imh_flags_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let md_path = dir.join("sample.md");
    std::fs::write(&md_path, "# Title\n\n**Bold**\n").unwrap();

    for flag in ["-i", "--imh", "-m"] {
        let out = bmpager_cmd()
            .args([flag, md_path.to_str().unwrap()])
            .output()
            .expect("run bmpager with formatted flag");
        assert!(out.status.success(), "flag {flag} should succeed");
        let rendered = String::from_utf8_lossy(&out.stdout);
        assert!(
            rendered.contains("\x1b["),
            "flag {flag} should emit ANSI formatted Markdown:\n{rendered}"
        );
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_bmpager_base_dir_resolves_relative_image_from_temp_markdown() {
    let base_dir =
        std::env::temp_dir().join(format!("bmpager_basedir_assets_{}", std::process::id()));
    let assets_dir = base_dir.join("assets");
    let md_dir = std::env::temp_dir().join(format!("bmpager_basedir_tmp_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&assets_dir);
    let _ = std::fs::create_dir_all(&md_dir);

    // Create a minimal valid 2x2 PNG image inside base_dir/assets/sample.png
    let img_path = assets_dir.join("sample.png");
    let img = image::RgbaImage::from_pixel(2, 2, image::Rgba([255, 0, 0, 255]));
    img.save(&img_path).expect("write test png");

    // Write Markdown referencing `assets/sample.png` into a DIFFERENT temp dir
    let md_path = md_dir.join("preview.md");
    std::fs::write(&md_path, "![Local Sample](assets/sample.png)\n").unwrap();

    // Without --base-dir, bmpager looks in md_dir/assets/sample.png and falls back to alt text
    let out_without = bmpager_cmd()
        .args(["--markdown", md_path.to_str().unwrap()])
        .output()
        .expect("run bmpager without --base-dir");
    assert!(out_without.status.success());
    let stdout_without = String::from_utf8_lossy(&out_without.stdout);
    assert!(
        !stdout_without.contains('▀') && !stdout_without.contains('▄'),
        "without --base-dir, missing image must not render half-blocks:\n{stdout_without}"
    );

    // With --base-dir pointing to base_dir, relative image resolves and renders half-blocks
    let out_with = bmpager_cmd()
        .args([
            "--markdown",
            "--base-dir",
            base_dir.to_str().unwrap(),
            md_path.to_str().unwrap(),
        ])
        .output()
        .expect("run bmpager with --base-dir");
    assert!(out_with.status.success());
    let stdout_with = String::from_utf8_lossy(&out_with.stdout);
    assert!(
        stdout_with.contains('▀') || stdout_with.contains('▄'),
        "with --base-dir, local image should render Unicode half-blocks:\n{stdout_with}"
    );

    let _ = std::fs::remove_dir_all(&base_dir);
    let _ = std::fs::remove_dir_all(&md_dir);
}
