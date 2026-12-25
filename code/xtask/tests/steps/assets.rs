// assets.rs Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
//! Executable requirements at the native asset exporter boundary.

use cucumber::{World, given, then, when};
use std::{
    fs,
    ops::Range,
    path::{Path, PathBuf},
    process::Command,
    sync::OnceLock,
    time::Instant,
};

#[path = "../../src/assets.rs"]
mod assets;

// Share only verified setup; each scenario owns independent source, Git and output files.
static COMPLETE_FIXTURE: OnceLock<PathBuf> = OnceLock::new();
static COMPLETE_EXPORT: OnceLock<std::result::Result<Vec<u8>, String>> = OnceLock::new();

#[derive(Debug, Default, World)]
struct Artwork {
    fixture: Option<tempfile::TempDir>,
    result: Option<std::result::Result<assets::Manifest, String>>,
    previous_manifest: Option<Vec<u8>>,
}

impl Artwork {
    fn root(&self) -> &Path {
        self.fixture.as_ref().unwrap().path()
    }

    fn target(&self) -> PathBuf {
        self.root().join(assets::TARGET)
    }
}

fn git(root: &Path, arguments: &[&str]) {
    let output = Command::new("git")
        .env("GIT_CONFIG_COUNT", "3")
        .env("GIT_CONFIG_KEY_0", "commit.gpgSign")
        .env("GIT_CONFIG_VALUE_0", "true")
        .env("GIT_CONFIG_KEY_1", "gpg.format")
        .env("GIT_CONFIG_VALUE_1", "openpgp")
        .env("GIT_CONFIG_KEY_2", "gpg.program")
        .env("GIT_CONFIG_VALUE_2", "/usr/bin/false")
        .current_dir(root)
        .args(arguments)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "fixture Git failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn commit(root: &Path) {
    git(
        root,
        &[
            "-c",
            "user.name=AssetTests",
            "-c",
            "user.email=assets@example.invalid",
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "commit.gpgSign=false",
            "commit",
            "--quiet",
            "--allow-empty",
            "-m",
            "Asset fixture",
        ],
    );
}

fn copy_directory(source: &Path, destination: &Path) {
    fs::create_dir_all(destination).unwrap();
    for entry in fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let kind = entry.file_type().unwrap();
        let target = destination.join(entry.file_name());
        if kind.is_dir() {
            copy_directory(&entry.path(), &target);
        } else {
            assert!(kind.is_file(), "fixture copies must not follow symlinks");
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

fn assert_export_identity(root: &Path, original: &[u8]) -> assets::Manifest {
    let target = root.join(assets::TARGET);
    let copied = fs::read(target.join("manifest.json")).unwrap();
    assert_eq!(copied, original);
    let manifest: assets::Manifest = serde_json::from_slice(&copied).unwrap();
    assert_eq!(manifest.git_sha, assets::head(root).unwrap());
    for (path, checksum) in manifest
        .sources
        .iter()
        .map(|source| (root.join(&source.path), &source.sha256))
        .chain(
            manifest
                .outputs
                .iter()
                .map(|output| (target.join(&output.path), &output.sha256)),
        )
    {
        assert_eq!(&assets::checksum(&path).unwrap(), checksum);
    }
    manifest
}

#[given("the canonical ScreenWake artwork masters")]
fn sources(world: &mut Artwork) {
    let generated = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/asset-scenarios");
    fs::create_dir_all(&generated).unwrap();
    world.fixture = Some(tempfile::tempdir_in(generated.canonicalize().unwrap()).unwrap());
    let directory = world.root().join("code/macos/ScreenWake/Resources/Artwork");
    fs::create_dir_all(&directory).unwrap();
    for (name, bytes) in [
        (
            "app.svg",
            include_bytes!("../../../macos/ScreenWake/Resources/Artwork/app.svg").as_slice(),
        ),
        (
            "menu-off.svg",
            include_bytes!("../../../macos/ScreenWake/Resources/Artwork/menu-off.svg").as_slice(),
        ),
        (
            "menu-on.svg",
            include_bytes!("../../../macos/ScreenWake/Resources/Artwork/menu-on.svg").as_slice(),
        ),
        (
            "menu-error.svg",
            include_bytes!("../../../macos/ScreenWake/Resources/Artwork/menu-error.svg").as_slice(),
        ),
    ] {
        fs::write(directory.join(name), bytes).unwrap();
    }
    if let Some(complete) = COMPLETE_FIXTURE.get() {
        copy_directory(&complete.join(".git"), &world.root().join(".git"));
        assert_eq!(
            assets::head(world.root()).unwrap(),
            assets::head(complete).unwrap()
        );
    } else {
        git(world.root(), &["init", "--quiet"]);
        commit(world.root());
    }
}

#[when("the native asset exporter runs")]
async fn export(world: &mut Artwork) {
    let root = world.root().to_path_buf();
    let (sender, receiver) = futures::channel::oneshot::channel();
    std::thread::spawn(move || {
        let result = assets::head(&root)
            .and_then(|sha| assets::export(&root, &sha))
            .map_err(|error| error.to_string());
        sender
            .send(result)
            .expect("scenario still owns its exporter result");
    });
    world.result = Some(
        receiver
            .await
            .expect("export worker completed without losing its result"),
    );
}

#[given("a complete current asset export")]
async fn existing(world: &mut Artwork) {
    let root = world.root().to_path_buf();
    let (sender, receiver) = futures::channel::oneshot::channel();
    std::thread::spawn(move || {
        let complete = COMPLETE_FIXTURE
            .get()
            .expect("the shared source fixture exists");
        let original = COMPLETE_EXPORT
            .get_or_init(|| {
                assets::head(complete)
                    .and_then(|sha| assets::export(complete, &sha))
                    .and_then(|_| {
                        Ok(fs::read(
                            complete.join(assets::TARGET).join("manifest.json"),
                        )?)
                    })
                    .map_err(|error| error.to_string())
            })
            .as_ref()
            .expect("the production exporter must create the shared complete fixture");
        let target = root.join(assets::TARGET);
        copy_directory(&complete.join(assets::TARGET), &target);
        let manifest = assert_export_identity(&root, original);
        sender
            .send((original.clone(), manifest))
            .expect("scenario still owns its isolated fixture");
    });
    let (original, manifest) = receiver
        .await
        .expect("shared fixture preparation completed");
    world.previous_manifest = Some(original);
    world.result = Some(Ok(manifest));
}

#[given(expr = "the {string} master defect")]
fn defect(world: &mut Artwork, kind: String) {
    let path = world
        .root()
        .join("code/macos/ScreenWake/Resources/Artwork/menu-on.svg");
    match kind.as_str() {
        "missing" => fs::remove_file(path).unwrap(),
        "malformed" => fs::write(path, "<svg").unwrap(),
        "external" => {
            let xml = fs::read_to_string(&path).unwrap().replace(
                "</svg>",
                r#"<image href="https://invalid.example/never-fetch.png"/></svg>"#,
            );
            fs::write(path, xml).unwrap();
        }
        "external mask" | "wrong mask" => {
            let reference = if kind == "external mask" {
                "https://invalid.example/mask.svg#cutout"
            } else {
                "#cabinet"
            };
            let xml = fs::read_to_string(&path).unwrap().replace(
                "</svg>",
                &format!(r#"<g mask="url({reference})"><rect width="1" height="1"/></g></svg>"#),
            );
            fs::write(path, xml).unwrap();
        }
        "ambiguous mask" => {
            let xml = fs::read_to_string(&path).unwrap().replacen(
                "</defs>",
                r#"<rect id="awake-eye-cutouts" width="1" height="1"/></defs>"#,
                1,
            );
            fs::write(path, xml).unwrap();
        }
        "dimensions" => {
            let xml = fs::read_to_string(&path)
                .unwrap()
                .replace("width=\"24\"", "width=\"25\"");
            fs::write(path, xml).unwrap();
        }
        other => panic!("unknown fixture defect: {other}"),
    }
}

#[then("it produces the complete native asset set and provenance manifest")]
fn exported(world: &mut Artwork) {
    let manifest = world
        .result
        .as_ref()
        .unwrap()
        .as_ref()
        .expect("valid source must export successfully");
    assert_eq!(manifest.outputs.len(), 23);
    assert_eq!(manifest.sources.len(), 4);
    assert_eq!(manifest.git_sha, assets::head(world.root()).unwrap());
    assets::verify(world.root(), &manifest.git_sha)
        .expect("fresh export must verify at the actual consumer boundary");
    for (stem, logical, suffix, size) in [
        ("menu", 24, "", 24),
        ("menu", 24, "@2x", 48),
        ("preview", 96, "", 96),
        ("preview", 96, "@2x", 192),
    ] {
        let mut images = Vec::new();
        for state in ["off", "on", "error"] {
            let image = resvg::tiny_skia::Pixmap::load_png(
                world.target().join(format!("{stem}-{state}{suffix}.png")),
            )
            .unwrap();
            assert_eq!((image.width(), image.height()), (size, size));
            let record = manifest
                .outputs
                .iter()
                .find(|record| record.path == format!("{stem}-{state}{suffix}.png"))
                .unwrap();
            assert_eq!(record.representations[0].logical_size, logical);
            assert!(image.pixels().iter().any(|pixel| pixel.alpha() == 0));
            assert!(image.pixels().iter().any(|pixel| pixel.alpha() != 0));
            assert!(
                image
                    .pixels()
                    .iter()
                    .all(|pixel| pixel.red() == 0 && pixel.green() == 0 && pixel.blue() == 0)
            );
            images.push(image);
        }

        assert_ne!(
            images[0].data(),
            images[1].data(),
            "sleepy and awake templates must remain distinguishable"
        );
        assert_ne!(
            images[0].data(),
            images[2].data(),
            "Error is not asleep Off"
        );
        assert_ne!(images[1].data(), images[2].data(), "Error is not awake On");
    }
    let family = icns::IconFamily::read(std::io::BufReader::new(
        fs::File::open(world.target().join("app.icns")).unwrap(),
    ))
    .unwrap();
    let mut sizes: Vec<_> = family
        .available_icons()
        .into_iter()
        .map(|kind| {
            let icon = family.get_icon_with_type(kind).unwrap();
            assert_eq!(icon.width(), icon.height());
            icon.width()
        })
        .collect();
    sizes.sort();
    assert_eq!(sizes, [16, 32, 32, 64, 128, 256, 256, 512, 512, 1024]);
    for (logical, scale) in [
        (16, 1),
        (16, 2),
        (32, 1),
        (32, 2),
        (128, 1),
        (128, 2),
        (256, 1),
        (256, 2),
        (512, 1),
        (512, 2),
    ] {
        let path = world.target().join(format!(
            "app.iconset/icon_{logical}x{logical}{}.png",
            if scale == 2 { "@2x" } else { "" }
        ));
        let image = resvg::tiny_skia::Pixmap::load_png(path).unwrap();
        assert_eq!(
            (image.width(), image.height()),
            (logical * scale, logical * scale)
        );
    }
}

fn raster(world: &Artwork, state: &str, size: u32) -> resvg::tiny_skia::Pixmap {
    world
        .result
        .as_ref()
        .unwrap()
        .as_ref()
        .expect("actual export");
    let (stem, suffix) = match size {
        24 => ("menu", ""),
        48 => ("menu", "@2x"),
        96 => ("preview", ""),
        192 => ("preview", "@2x"),
        _ => panic!("unsupported native density"),
    };
    resvg::tiny_skia::Pixmap::load_png(world.target().join(format!("{stem}-{state}{suffix}.png")))
        .unwrap()
}

fn alpha_at(image: &resvg::tiny_skia::Pixmap, x: f64, y: f64) -> u8 {
    let scale = f64::from(image.width()) / 24.0;
    image
        .pixel((x * scale) as u32, (y * scale) as u32)
        .unwrap()
        .alpha()
}

fn has_ink(image: &resvg::tiny_skia::Pixmap, columns: Range<u32>, rows: Range<u32>) -> bool {
    let scale = image.width() / 24;
    (rows.start * scale..rows.end * scale).any(|y| {
        (columns.start * scale..columns.end * scale)
            .any(|x| image.pixel(x, y).unwrap().alpha() > 64)
    })
}

const ANTENNA_MOUNT_X: f64 = 4.4;

fn both_antenna_rays_visible(image: &resvg::tiny_skia::Pixmap) -> bool {
    alpha_at(image, ANTENNA_MOUNT_X - 2.0, 5.3) > 64
        && alpha_at(image, ANTENNA_MOUNT_X + 1.6, 4.7) > 64
}

#[then("Apple-decoded ICNS pixels match every source PNG within two channel levels")]
fn apple_decodes_icon(world: &mut Artwork) {
    world
        .previous_manifest
        .as_ref()
        .expect("platform decoding requires a verified complete production export");
    let directory = tempfile::tempdir_in(world.root().join("target")).unwrap();
    let decoded = directory.path().join("decoded.iconset");
    let output = Command::new("/usr/bin/iconutil")
        .args(["-c", "iconset", "-o"])
        .arg(&decoded)
        .arg(world.target().join("app.icns"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "Apple iconutil decode failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let mut failures = Vec::new();
    for (logical, scale) in [
        (16, 1),
        (16, 2),
        (32, 1),
        (32, 2),
        (128, 1),
        (128, 2),
        (256, 1),
        (256, 2),
        (512, 1),
        (512, 2),
    ] {
        let name = format!(
            "icon_{logical}x{logical}{}.png",
            if scale == 2 { "@2x" } else { "" }
        );
        let actual = resvg::tiny_skia::Pixmap::load_png(decoded.join(&name)).unwrap();
        let expected =
            resvg::tiny_skia::Pixmap::load_png(world.target().join("app.iconset").join(&name))
                .unwrap();
        assert_eq!(
            (actual.width(), actual.height()),
            (expected.width(), expected.height()),
            "{name}"
        );
        let maximum = actual
            .data()
            .iter()
            .zip(expected.data())
            .map(|(a, b)| a.abs_diff(*b))
            .max()
            .unwrap();
        println!("APPLE_ICON_PIXELS {name} max_premultiplied_rgba_delta={maximum} tolerance=2");
        if maximum > 2 {
            failures.push(format!("{name}: maximum channel difference {maximum}"));
        }
    }
    assert!(
        failures.is_empty(),
        "Apple ICNS decoding differs from exported artwork: {}",
        failures.join("; ")
    );
}

#[then(
    "the control panel is left of the screen and the antenna base is in the cabinet's left half"
)]
fn detailed_left_controls(world: &mut Artwork) {
    let bytes = fs::read(
        world
            .root()
            .join("code/macos/ScreenWake/Resources/Artwork/app.svg"),
    )
    .unwrap();
    let tree = resvg::usvg::Tree::from_data(&bytes, &resvg::usvg::Options::default()).unwrap();
    let controls = tree.node_by_id("control-panel").unwrap().abs_bounding_box();
    let screen = tree.node_by_id("screen-bezel").unwrap().abs_bounding_box();
    let cabinet = tree.node_by_id("cabinet").unwrap().abs_bounding_box();
    let resvg::usvg::Node::Group(antenna) = tree.node_by_id("antenna").unwrap() else {
        panic!("antenna group missing")
    };
    let path = antenna
        .children()
        .iter()
        .find_map(|node| {
            if let resvg::usvg::Node::Path(path) = node {
                Some(path)
            } else {
                None
            }
        })
        .unwrap();
    let resvg::tiny_skia::PathSegment::MoveTo(mut base) = path.data().segments().next().unwrap()
    else {
        panic!("antenna base missing")
    };
    path.abs_transform().map_point(&mut base);
    let controls_center = controls.left() + controls.width() / 2.0;
    let screen_center = screen.left() + screen.width() / 2.0;
    let cabinet_center = cabinet.left() + cabinet.width() / 2.0;
    println!(
        "DETAILED_TV_LAYOUT controls_center={controls_center} screen_center={screen_center} antenna_base_x={} cabinet_center={cabinet_center}",
        base.x
    );
    assert!(
        controls_center < screen_center && base.x < cabinet_center,
        "Detailed TV must match left-side menu controls/antenna: controls={controls_center}, screen={screen_center}, base={}, cabinet={cabinet_center}",
        base.x
    );
}

fn effective_stroke(node: roxmltree::Node<'_, '_>) -> f64 {
    node.ancestors()
        .find_map(|node| node.attribute("stroke-width"))
        .expect("the rendered outline has an explicit or inherited stroke")
        .parse()
        .unwrap()
}

fn antenna_path(tree: &resvg::usvg::Tree) -> &resvg::usvg::Path {
    let resvg::usvg::Node::Path(path) = tree.node_by_id("left-rabbit-ears").unwrap() else {
        panic!("the antenna must be a stroked path");
    };
    path
}

fn antenna_raster(source: &str, size: u32) -> resvg::tiny_skia::Pixmap {
    let tree = resvg::usvg::Tree::from_str(source, &resvg::usvg::Options::default()).unwrap();
    let path = antenna_path(&tree);
    let mut image = resvg::tiny_skia::Pixmap::new(size, size).unwrap();
    let scale = size as f32 / tree.size().width();
    image.stroke_path(
        path.data(),
        &resvg::tiny_skia::Paint::default(),
        &path.stroke().unwrap().to_tiny_skia(),
        resvg::tiny_skia::Transform::from_scale(scale, scale).pre_concat(path.abs_transform()),
        None,
    );
    image
}

fn antenna_line_points(source: &str) -> [resvg::tiny_skia::Point; 3] {
    use resvg::tiny_skia::PathSegment::{LineTo, MoveTo};

    let tree = resvg::usvg::Tree::from_str(source, &resvg::usvg::Options::default()).unwrap();
    let path = antenna_path(&tree);
    let mut segments = path.data().segments();
    let (Some(MoveTo(left)), Some(LineTo(mount)), Some(LineTo(right)), None) = (
        segments.next(),
        segments.next(),
        segments.next(),
        segments.next(),
    ) else {
        panic!("the antenna must have two straight rays meeting at one mount");
    };
    let mut points = [left, mount, right];
    for point in &mut points {
        path.abs_transform().map_point(point);
    }
    points
}

fn check_antenna_fit(world: &Artwork, state: &str, source: &str, sizes: &[u32]) {
    let tree = resvg::usvg::Tree::from_str(source, &resvg::usvg::Options::default()).unwrap();
    let antenna = tree.node_by_id("left-rabbit-ears").unwrap();
    let cabinet = tree.node_by_id("cabinet").unwrap();
    let lower_edge =
        2.0 * cabinet.abs_bounding_box().top() - cabinet.abs_stroke_bounding_box().top();
    let bounds = antenna.abs_stroke_bounding_box();
    let document = roxmltree::Document::parse(source).unwrap();
    let antenna_xml = document
        .descendants()
        .find(|node| node.attribute("id") == Some("left-rabbit-ears"))
        .unwrap();
    let mut without_antenna = source.to_owned();
    without_antenna.replace_range(antenna_xml.range(), "");
    let mut failures = Vec::new();
    if bounds.bottom() > lower_edge {
        failures.push(format!(
            "{state}: full transformed antenna stroke ends at {}, below cabinet top-stroke lower edge {lower_edge}",
            bounds.bottom()
        ));
    }
    for &size in sizes {
        let scale = size as f32 / tree.size().width();
        let rays = antenna_raster(source, size);
        let image = raster(world, state, size);
        let reference = native_raster(&without_antenna, size);
        let first_interior_row = (lower_edge * scale).ceil() as u32;
        let last_ray_row = (0..size)
            .rfind(|&y| (0..size).any(|x| rays.pixel(x, y).unwrap().alpha() != 0))
            .expect("both antenna rays must actually render");
        for y in 0..first_interior_row {
            for x in 0..size {
                let ray = u16::from(rays.pixel(x, y).unwrap().alpha());
                let background = u16::from(reference.pixel(x, y).unwrap().alpha());
                let actual = u16::from(image.pixel(x, y).unwrap().alpha());
                // Black ray ink only adds coverage not already occupied by the roof or eyes.
                let expected = background + (ray * (255 - background) + 127) / 255;
                assert_eq!(
                    actual, expected,
                    "{state}/{size}: exported antenna alpha at ({x}, {y}), ray {ray}, background {background}"
                );
            }
        }
        let leaked_pixels = (first_interior_row..size)
            .flat_map(|y| (0..size).map(move |x| (x, y)))
            .filter(|&(x, y)| {
                rays.pixel(x, y).unwrap().alpha() != 0 || image.pixel(x, y) != reference.pixel(x, y)
            })
            .count();
        println!(
            "ANTENNA_FIT {state}/{size} stroke_bottom={} cabinet_lower_edge={lower_edge} last_ray_row={last_ray_row} first_interior_row={first_interior_row} leaked_pixels={leaked_pixels}",
            bounds.bottom()
        );
        if leaked_pixels != 0 {
            failures.push(format!(
                "{state}/{size}: {leaked_pixels} antenna or exported pixels enter the cabinet interior"
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[then("all faces share the left antenna and its full stroke stays above the cabinet interior")]
fn antenna_stays_above_interior(world: &mut Artwork) {
    let source = |state| {
        fs::read_to_string(world.root().join(format!(
            "code/macos/ScreenWake/Resources/Artwork/menu-{state}.svg"
        )))
        .unwrap()
    };
    let [off, on, error] = ["off", "on", "error"].map(source);
    for (state, source) in [("off", &off), ("on", &on), ("error", &error)] {
        check_antenna_fit(world, state, source, &[24, 48, 96, 192]);
    }
    for size in [24, 48, 96, 192] {
        let reference = antenna_raster(&on, size);
        for (state, source) in [("off", &off), ("error", &error)] {
            assert!(
                antenna_raster(source, size).data() == reference.data(),
                "{state}/{size}: antenna must match the On antenna exactly"
            );
        }
    }
    let [_, mount, _] = antenna_line_points(&on);
    assert!(
        (f64::from(mount.x) - ANTENNA_MOUNT_X).abs() < 1e-5,
        "the shared antenna mount must move left to x={ANTENNA_MOUNT_X}, got {mount:?}"
    );
}

#[then("all densities show lower short antenna rays without a horizontal base")]
fn short_rays_without_base(world: &mut Artwork) {
    for state in ["off", "on", "error"] {
        let source = fs::read_to_string(world.root().join(format!(
            "code/macos/ScreenWake/Resources/Artwork/menu-{state}.svg"
        )))
        .unwrap();
        check_short_rays(world, state, &source, &[24, 48, 96, 192]).unwrap();
    }
}

fn check_short_rays(
    world: &Artwork,
    state: &str,
    source: &str,
    sizes: &[u32],
) -> Result<(), String> {
    for &size in sizes {
        let image = raster(world, state, size);
        let scale = size as f32 / 24.0;
        let rays = antenna_raster(source, size);
        if [-2.0, -1.5, 1.5, 2.0]
            .iter()
            .any(|&offset| alpha_at(&rays, ANTENNA_MOUNT_X + offset, 7.5) >= 64)
        {
            return Err(format!("{state}/{size}: horizontal antenna base"));
        }
        let top = (0..size)
            .find(|&y| (0..size).any(|x| rays.pixel(x, y).unwrap().alpha() > 64))
            .unwrap();
        assert!(
            top as f32 / scale >= 3.9,
            "{state}/{size}: antenna tips remain too high"
        );
        assert!(
            both_antenna_rays_visible(&image),
            "{state}/{size}: both lowered rays remain visible"
        );
    }
    Ok(())
}

fn transformed_antenna_source(source: &str, ancestor: bool) -> String {
    let document = roxmltree::Document::parse(source).unwrap();
    let xml = document
        .descendants()
        .find(|node| node.attribute("id") == Some("left-rabbit-ears"))
        .unwrap();
    let tree = resvg::usvg::Tree::from_str(source, &resvg::usvg::Options::default()).unwrap();
    let path = antenna_path(&tree);
    let shifted: String = path
        .data()
        .segments()
        .map(|segment| match segment {
            resvg::tiny_skia::PathSegment::MoveTo(point) => {
                format!("M{} {}", point.x - 2.0, point.y)
            }
            resvg::tiny_skia::PathSegment::LineTo(point) => {
                format!("L{} {}", point.x - 2.0, point.y)
            }
            _ => panic!("the paired antenna rays must remain straight lines"),
        })
        .collect();
    let path_xml = &source[xml.range()];
    let shifted = path_xml.replace(xml.attribute("d").unwrap(), &shifted);
    if ancestor {
        source.replace(
            path_xml,
            &format!("<g transform=\"translate(2 0)\">{shifted}</g>"),
        )
    } else {
        source.replace(
            path_xml,
            &shifted.replace("<path ", "<path transform=\"translate(2 0)\" "),
        )
    }
}

fn native_raster(source: &str, size: u32) -> resvg::tiny_skia::Pixmap {
    let tree = resvg::usvg::Tree::from_str(source, &resvg::usvg::Options::default()).unwrap();
    let mut pixels = resvg::tiny_skia::Pixmap::new(size, size).unwrap();
    let scale = size as f32 / 24.0;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixels.as_mut(),
    );
    pixels
}

fn awake_eyes_source(source: &str) -> String {
    let document = roxmltree::Document::parse(source).unwrap();
    let root = document.root_element();
    let definitions = root
        .children()
        .find(|node| node.has_tag_name("defs"))
        .expect("the eye reference needs the local mask definitions");
    let eyes = root
        .children()
        .find(|node| node.attribute("id") == Some("wide-open-eyes"))
        .expect("the On reference needs both visible eyes");
    let shapes: Vec<_> = eyes
        .children()
        .filter(roxmltree::Node::is_element)
        .collect();
    assert!(
        shapes.len() == 2 && shapes.iter().all(|node| node.has_tag_name("ellipse")),
        "only the two eye shapes may contribute to the reference raster"
    );
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">{}{}</svg>"#,
        &source[definitions.range()],
        &source[eyes.range()]
    )
}

#[then("equivalent transformed antenna geometry passes the real raster requirements")]
fn equivalent_antenna_transform(world: &mut Artwork) {
    world.result = Some(
        assets::verify(world.root(), &assets::head(world.root()).unwrap())
            .map_err(|error| error.to_string()),
    );
    for state in ["off", "on", "error"] {
        let source = fs::read_to_string(world.root().join(format!(
            "code/macos/ScreenWake/Resources/Artwork/menu-{state}.svg"
        )))
        .unwrap();
        for ancestor in [false, true] {
            let equivalent = transformed_antenna_source(&source, ancestor);
            for size in [24, 48, 96, 192] {
                assert_eq!(
                    native_raster(&equivalent, size).data(),
                    raster(world, state, size).data(),
                    "equivalent transform must match actual canonical exporter pixels"
                );
            }
            check_short_rays(world, state, &equivalent, &[24, 48, 96, 192]).unwrap();
            check_antenna_fit(world, state, &equivalent, &[24, 48, 96, 192]);
        }
    }
}

#[then("isolated left and right antenna base mutants fail the real raster requirements")]
fn reject_base_mutants(world: &mut Artwork) {
    world.result = Some(
        assets::verify(world.root(), &assets::head(world.root()).unwrap())
            .map_err(|error| error.to_string()),
    );
    let source = fs::read_to_string(
        world
            .root()
            .join("code/macos/ScreenWake/Resources/Artwork/menu-off.svg"),
    )
    .unwrap();
    let document = roxmltree::Document::parse(&source).unwrap();
    let data = document
        .descendants()
        .find(|node| node.attribute("id") == Some("left-rabbit-ears"))
        .unwrap()
        .attribute("d")
        .unwrap();
    for segment in [
        format!("M{} 7.5H{ANTENNA_MOUNT_X}", ANTENNA_MOUNT_X - 2.0),
        format!("M{ANTENNA_MOUNT_X} 7.5H{}", ANTENNA_MOUNT_X + 2.0),
    ] {
        let mutant = source.replace(&format!("d=\"{data}\""), &format!("d=\"{data}{segment}\""));
        for size in [24, 48, 96, 192] {
            let result = check_short_rays(world, "off", &mutant, &[size]);
            assert!(
                result
                    .as_ref()
                    .is_err_and(|error| error.contains("horizontal antenna base")),
                "a rasterized {size}px {segment} mutant must fail the no-base requirement: {result:?}"
            );
        }
    }
}

#[then(
    "all densities retain smaller paired left ears and fit taller equally weighted cabinet and screen borders"
)]
fn compact_ears_and_borders(world: &mut Artwork) {
    let mut failures = Vec::new();
    for state in ["off", "on", "error"] {
        let source = fs::read_to_string(world.root().join(format!(
            "code/macos/ScreenWake/Resources/Artwork/menu-{state}.svg"
        )))
        .unwrap();
        let document = roxmltree::Document::parse(&source).unwrap();
        let outline = |id| {
            document
                .descendants()
                .find(|node| node.attribute("id") == Some(id))
                .unwrap()
        };
        let cabinet = effective_stroke(outline("cabinet"));
        let screen = effective_stroke(outline("inset-screen"));
        if (cabinet - screen).abs() > f64::EPSILON {
            failures.push(format!(
                "{state}: cabinet stroke {cabinet} != screen {screen}"
            ));
        }
        assert_eq!(effective_stroke(outline("left-rabbit-ears")), 1.4);
        for size in [24, 48, 96, 192] {
            let image = raster(world, state, size);
            let rays = antenna_raster(&source, size);
            let scale = size / 24;
            let ink = |left, right, top, bottom| {
                (top * scale..bottom * scale)
                    .flat_map(|y| (left * scale..right * scale).map(move |x| (x, y)))
                    .filter(|&(x, y)| rays.pixel(x, y).unwrap().alpha() > 64)
                    .count()
            };
            if ink(0, 10, 0, 2) != 0 {
                failures.push(format!(
                    "{state}/{size}: ears still reach the old tall silhouette"
                ));
            }
            assert!(
                ink(2, 5, 3, 6) > 0 && ink(5, 10, 3, 6) > 0,
                "{state}/{size}: both shortened left strokes must remain visible"
            );
            for (row, columns, alpha) in [(21, 7..19, 255), (22, 7..19, 0), (23, 3..21, 255)] {
                for y in row * scale..(row + 1) * scale {
                    for x in columns.start * scale..columns.end * scale {
                        assert_eq!(
                            image.pixel(x, y).unwrap().alpha(),
                            alpha,
                            "{state}/{size}: taller inset, clear gap and full cabinet bottom at ({x}, {y})"
                        );
                    }
                }
            }
            let column_ink = |top, bottom| -> u32 {
                (top * scale..bottom * scale)
                    .map(|y| u32::from(image.pixel(13 * scale, y).unwrap().alpha()))
                    .sum()
            };
            let (outer, inner, gap) = if state == "on" {
                (column_ink(23, 24), column_ink(21, 22), 22)
            } else {
                (column_ink(6, 9), column_ink(9, 11), 8)
            };
            if outer.abs_diff(inner) > 2 {
                failures.push(format!(
                    "{state}/{size}: rendered border ink {outer} != {inner}"
                ));
            }
            assert!(outer > 0 && inner > 0);
            if image.pixel(13 * scale, gap * scale).unwrap().alpha() != 0 {
                failures.push(format!(
                    "{state}/{size}: cabinet and inset need transparent separation"
                ));
            }
            println!("ARTWORK_BORDER {state}/{size} outer_alpha={outer} inner_alpha={inner}");
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[then("the solid awake eyes cover both top borders with clear pupils and a straight mouth")]
fn awake_eyes_and_mouth(world: &mut Artwork) {
    let source = fs::read_to_string(
        world
            .root()
            .join("code/macos/ScreenWake/Resources/Artwork/menu-on.svg"),
    )
    .unwrap();
    let eyes_source = awake_eyes_source(&source);
    for size in [24, 48, 96, 192] {
        let image = raster(world, "on", size);
        let eyes = native_raster(&eyes_source, size);
        let scale = size / 24;
        let at = |x, y| alpha_at(&image, x, y);
        for cx in [9.1, 16.5] {
            assert!(
                at(cx, 5.4) > 64,
                "on/{size}: eye at {cx} rises above the cabinet"
            );
            let pupil = at(cx, 11.5);
            let fill = [at(cx - 2.0, 11.5), at(cx + 2.0, 11.5)];
            assert!(
                pupil == 0 && fill.into_iter().all(|alpha| alpha >= 192),
                "on/{size}: eye at {cx} needs an inked surround and transparent pupil, got pupil alpha {pupil} and fill alpha {fill:?}"
            );
            let center = (cx * f64::from(scale)) as u32;
            for row in [7, 9] {
                for y in row * scale..(row + 1) * scale {
                    for x in center - scale..center + scale {
                        assert_eq!(
                            image.pixel(x, y).unwrap().alpha(),
                            255,
                            "on/{size}: solid eye at {cx} must cover the top border at ({x}, {y})"
                        );
                    }
                }
            }
            for y in 10 * scale..13 * scale {
                for x in center - 2 * scale..=center + 2 * scale {
                    assert_eq!(
                        image.pixel(x, y),
                        eyes.pixel(x, y),
                        "on/{size}: no frame ink through the pupil at ({x}, {y})"
                    );
                }
            }
        }
        assert!(
            at(13.0, 7.5) > 64,
            "on/{size}: the eyes do not erase the entire cabinet top"
        );
        for x in 10 * scale..17 * scale {
            let mouth_row = (18.5 * f64::from(scale)) as u32;
            assert!(
                image.pixel(x, mouth_row).unwrap().alpha() > 64,
                "on/{size}: mouth stays continuous at x={x}"
            );
            // The eye tips can occupy part of the row above the straight mouth.
            for y in (17 * scale..18 * scale).chain(19 * scale..20 * scale) {
                assert_eq!(
                    image.pixel(x, y),
                    eyes.pixel(x, y),
                    "on/{size}: boxed mouth ink at ({x}, {y})"
                );
            }
        }
    }
}

#[then("the three left-shifted sleep marks ascend with a full logical pixel of cabinet clearance")]
fn sleep_clearance(world: &mut Artwork) {
    let source = fs::read(
        world
            .root()
            .join("code/macos/ScreenWake/Resources/Artwork/menu-off.svg"),
    )
    .unwrap();
    let tree = resvg::usvg::Tree::from_data(&source, &resvg::usvg::Options::default()).unwrap();
    let resvg::usvg::Node::Group(marks) = tree.node_by_id("right-sleep-marks").unwrap() else {
        panic!("the Off sleep marks must render as a group");
    };
    let bounds: Vec<_> = marks
        .children()
        .iter()
        .map(|glyph| {
            let bounds = glyph.abs_bounding_box();
            [bounds.left(), bounds.top(), bounds.right(), bounds.bottom()]
        })
        .collect();
    assert_eq!(
        bounds,
        [
            [11.5, 3.5, 13.5, 5.5],
            [15.0, 2.25, 17.5, 4.75],
            [19.0, 1.0, 22.0, 4.0],
        ],
        "each left-shifted sleep mark keeps its [left, top, right, bottom] bounds"
    );

    let glyph_columns = [(11, 14), (15, 18), (19, 23)];
    let [(smallest_left, smallest_right), ..] = glyph_columns;
    for size in [24, 48, 96, 192] {
        let image = raster(world, "off", size);
        let scale = size / 24;
        assert!(
            (0..7 * scale)
                .all(|y| (23 * scale..size).all(|x| image.pixel(x, y).unwrap().alpha() == 0)),
            "off/{size}: left-shifted sleep marks leave a clear right margin"
        );
        let bottom = (0..7 * scale)
            .filter(|&y| {
                (smallest_left * scale..smallest_right * scale)
                    .any(|x| image.pixel(x, y).unwrap().alpha() != 0)
            })
            .max()
            .expect("the smallest z visibly renders");
        let cabinet_top = (7 * scale..9 * scale)
            .find(|&y| image.pixel(13 * scale, y).unwrap().alpha() != 0)
            .expect("the cabinet visibly renders");
        let clear_rows = cabinet_top.saturating_sub(bottom + 1);
        assert!(
            clear_rows >= scale,
            "off/{size}: smallest z needs {scale} fully transparent rows, got {clear_rows}"
        );
        let centers: Vec<_> = glyph_columns
            .into_iter()
            .map(|(left, right)| {
                (0..7 * scale)
                    .flat_map(|y| (left * scale..right * scale).map(move |x| (x, y)))
                    .fold((0.0, 0.0), |(weighted_y, weight), (x, y)| {
                        let alpha = f64::from(image.pixel(x, y).unwrap().alpha());
                        (weighted_y + f64::from(y) * alpha, weight + alpha)
                    })
            })
            .map(|(weighted_y, weight)| {
                assert!(weight > 0.0, "all three sleep marks render");
                weighted_y / weight / f64::from(scale)
            })
            .collect();
        assert!(
            centers.windows(2).all(|pair| pair[0] - pair[1] > 0.5),
            "sleep marks ascend right"
        );
        if size >= 48 {
            assert!(
                (0..size).all(|x| image.pixel(x, 0).unwrap().alpha() == 0),
                "resolved stroke caps are not clipped at the top"
            );
        }
        println!(
            "ARTWORK_SLEEP size={size} clear_rows={clear_rows} centers={centers:?} logical_gap={}",
            f64::from(clear_rows) / f64::from(scale)
        );
    }
}

#[then(
    "rendered TV faces have inset screens and left ears with sleep marks only at the Off upper right"
)]
fn tv_faces(world: &mut Artwork) {
    world
        .result
        .as_ref()
        .unwrap()
        .as_ref()
        .expect("canonical sources must actually render");
    for state in ["off", "on", "error"] {
        let source = fs::read_to_string(world.root().join(format!(
            "code/macos/ScreenWake/Resources/Artwork/menu-{state}.svg"
        )))
        .unwrap();
        let document = roxmltree::Document::parse(&source).unwrap();
        let rectangles: Vec<[f64; 4]> = ["cabinet", "inset-screen"]
            .into_iter()
            .map(|name| {
                let node = document
                    .descendants()
                    .find(|node| node.attribute("id") == Some(name))
                    .expect("both the outer cabinet and inset screen must exist");
                ["x", "y", "width", "height"]
                    .map(|key| node.attribute(key).unwrap().parse().unwrap())
            })
            .collect();
        let [x, y, width, height] = rectangles[0];
        let [sx, sy, sw, sh] = rectangles[1];
        assert_eq!(
            [x, y, width, sx, sy, sw],
            [0.5, 7.5, 23.0, 4.5, 9.5, 16.5],
            "{state}: the taller outlines keep their original width and top position"
        );
        assert!(
            width > height && sw > sh,
            "cabinet and screen read as landscape television, not a rounded square"
        );
        assert!(
            sx > x && sy > y && sx + sw < x + width && sy + sh < y + height,
            "the screen outline must sit distinctly inside the cabinet"
        );
        let eyes_source = (state == "on").then(|| awake_eyes_source(&source));
        for size in [24, 48, 96, 192] {
            let image = raster(world, state, size);
            let alpha = |x, y| alpha_at(&image, x, y);
            assert!(
                alpha(sx, 18.0) > 64,
                "{state} at {size}px must visibly render the inset screen independently of its outer cabinet"
            );
            assert!(
                has_ink(&image, 0..11, 0..6),
                "both ears belong at the upper left"
            );
            assert!(
                both_antenna_rays_visible(&image),
                "both distinct shortened left rabbit-ear strokes must actually render"
            );
            if let Some(source) = &eyes_source {
                let eyes = native_raster(source, size);
                let scale = size / 24;
                for y in 0..6 * scale {
                    for x in 11 * scale..size {
                        assert_eq!(
                            image.pixel(x, y),
                            eyes.pixel(x, y),
                            "on/{size}: only the eyes belong in the upper right at ({x}, {y})"
                        );
                    }
                }
            } else {
                assert_eq!(
                    has_ink(&image, 11..24, 0..6),
                    state == "off",
                    "only sleeping Off has upper-right Zzz"
                );
            }
            if size >= 96 {
                match state {
                    "off" => {
                        assert!(
                            alpha(9.0, 14.25) > 64 && alpha(9.0, 11.5) == 0,
                            "Off eyes are closed, not wide-open or crossed"
                        );
                        assert!(
                            alpha(13.0, 18.75) > 64 && alpha(13.0, 17.0) == 0,
                            "the sleeping mouth curves down to a smile"
                        );
                    }
                    "on" => {
                        assert!(alpha(9.1, 5.4) > 64, "On eyes extend above the cabinet");
                        for x in [10.0, 12.0, 14.0, 16.0] {
                            assert!(alpha(x, 18.5) > 64, "On has one continuous mouth line");
                        }
                        assert_eq!(alpha(13.0, 17.5), 0, "mouth has no upper box edge");
                        assert_eq!(alpha(13.0, 19.5), 0, "mouth has no lower box edge");
                    }
                    "error" => {
                        for x in [7.5, 10.5, 15.5, 18.5] {
                            for y in [12.0, 15.0] {
                                assert!(alpha(x, y) > 64, "Error eyes visibly cross");
                            }
                        }
                        assert!(
                            alpha(13.0, 17.75) > 64 && alpha(13.0, 19.5) == 0,
                            "the attention mouth curves up to a frown"
                        );
                    }
                    _ => unreachable!(),
                }
            }
        }
    }
}

#[then(
    "all native densities show the same two left selectors separated from the inset screen border"
)]
fn selector_dots(world: &mut Artwork) {
    world
        .result
        .as_ref()
        .unwrap()
        .as_ref()
        .expect("actual export");
    for state in ["off", "on", "error"] {
        for size in [24, 48, 96, 192] {
            let image = raster(world, state, size);
            let alpha = |x, y| alpha_at(&image, x, y);
            let scale = size / 24;
            let expected: Vec<_> = [255, 0, 255, 0, 255]
                .into_iter()
                .flat_map(|alpha| std::iter::repeat_n(alpha, scale as usize))
                .collect();
            for row in 10..20 {
                for y in row * scale..(row + 1) * scale {
                    if row != 12 && row != 15 {
                        assert!(
                            (2 * scale..3 * scale).all(|x| image.pixel(x, y).unwrap().alpha() == 0),
                            "{state}/{size}: no selector outside rows 12 and 15 (row {y})"
                        );
                        continue;
                    }
                    let columns: Vec<_> = (0..5 * scale)
                        .map(|x| image.pixel(x, y).unwrap().alpha())
                        .collect();
                    println!("SELECTOR_PIXELS {state}/{size} row={y} alpha={columns:?}");
                    assert_eq!(
                        columns, expected,
                        "{state}/{size}: outer edge, space, selector, space, screen edge"
                    );
                }
            }
            assert!(
                alpha(4.0, 15.0) > 64,
                "{state}/{size}: moved screen border remains visible"
            );
            assert_eq!(
                alpha(3.0, 15.0),
                0,
                "{state}/{size}: controls and screen retain clear negative space"
            );
            assert!(
                has_ink(&image, 7..11, 11..16)
                    && has_ink(&image, 15..19, 11..16)
                    && has_ink(&image, 9..17, 17..20),
                "{state}/{size}: both eyes and the mouth remain legible inside the inset"
            );
        }
    }
}

#[then(expr = "export fails with {string} and no published manifest")]
fn rejected(world: &mut Artwork, message: String) {
    let error = world.result.as_ref().unwrap().as_ref().unwrap_err();
    assert!(error.contains(&message), "{error}");
    assert!(!world.target().join("manifest.json").exists());
}

#[when("a valid source changes after export")]
fn change_source(world: &mut Artwork) {
    let path = world
        .root()
        .join("code/macos/ScreenWake/Resources/Artwork/app.svg");
    let xml = fs::read_to_string(&path).unwrap().replace(
        "AI2ScreenWake sleepy television",
        "AI2ScreenWake sleeping television",
    );
    fs::write(path, xml).unwrap();
}

#[then("current verification rejects stale sources")]
fn stale_source(world: &mut Artwork) {
    let error = assets::verify(world.root(), &assets::head(world.root()).unwrap())
        .unwrap_err()
        .to_string();
    assert!(error.contains("stale or mixed source"), "{error}");
}

#[when("the fixture advances to a new commit")]
fn advance(world: &mut Artwork) {
    commit(world.root());
}

#[then("current verification rejects stale commit identity")]
fn stale_head(world: &mut Artwork) {
    let error = assets::verify(world.root(), &assets::head(world.root()).unwrap())
        .unwrap_err()
        .to_string();
    assert!(error.contains("commit/target/renderer"), "{error}");
}

#[when("an unexpected output appears")]
fn extra(world: &mut Artwork) {
    fs::write(world.target().join("unrecognized.txt"), b"preserve me").unwrap();
}

#[then("verification rejects the extra output and regeneration preserves it")]
fn preserve_extra(world: &mut Artwork) {
    let sha = assets::head(world.root()).unwrap();
    assert!(assets::verify(world.root(), &sha).is_err());
    assert!(assets::export(world.root(), &sha).is_err());
    assert_eq!(
        fs::read(world.target().join("unrecognized.txt")).unwrap(),
        b"preserve me"
    );
    assert_eq!(
        fs::read(world.target().join("manifest.json")).unwrap(),
        *world.previous_manifest.as_ref().unwrap()
    );
}

#[then("export fails without changing the previous manifest")]
fn preserve_previous(world: &mut Artwork) {
    assert!(world.result.as_ref().unwrap().is_err());
    assert_eq!(
        fs::read(world.target().join("manifest.json")).unwrap(),
        *world.previous_manifest.as_ref().unwrap()
    );
    assert!(assets::verify(world.root(), &assets::head(world.root()).unwrap()).is_err());
}

fn main() {
    let started = Instant::now();
    let mut complete = Artwork::default();
    sources(&mut complete);
    COMPLETE_FIXTURE.set(complete.root().to_path_buf()).unwrap();
    futures::executor::block_on(
        Artwork::cucumber()
            .max_concurrent_scenarios(3)
            .fail_on_skipped()
            .run_and_exit("tests/features/assets.feature"),
    );
    if let Some(original_manifest) = COMPLETE_EXPORT.get() {
        assert_export_identity(complete.root(), original_manifest.as_ref().unwrap());
    }
    drop(complete);
    assert!(
        started.elapsed().as_secs_f64() < 10.0,
        "focused asset scenarios exceeded 10 seconds"
    );
    println!(
        "ASSET_SCENARIOS_OK workers=3 elapsed_seconds={:.6}",
        started.elapsed().as_secs_f64()
    );
}
// end assets.rs
