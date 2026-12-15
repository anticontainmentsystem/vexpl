use crate::platform::PlatformAdapter;
use crate::scanner::Category;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Debug, Clone, Default)]
pub struct ClassificationStats {
    pub by_custom: u64,
    pub by_curated: u64,
    pub by_mime: u64,
    pub by_os_lookup: u64,
    pub by_magic_bytes: u64,
    pub remaining_other: u64,
    /// Raw extension (e.g. ".foo" or "(none)") -> file count for files still in Other
    pub other_extensions: HashMap<String, u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExtResolution {
    Curated(Category),
    Mime(Category),
    OsNative(Category),
    Unknown,
}

pub struct FileClassifier {
    platform: Arc<dyn PlatformAdapter>,
    custom_rules: HashMap<String, Category>,
    ext_cache: HashMap<String, ExtResolution>,
    pub stats: ClassificationStats,
}

impl FileClassifier {
    pub fn new(
        platform: Arc<dyn PlatformAdapter>,
        custom_rules: HashMap<String, Category>,
    ) -> Self {
        Self {
            platform,
            custom_rules,
            ext_cache: HashMap::with_capacity(256),
            stats: ClassificationStats::default(),
        }
    }

    /// Classifies a file using 5 layered tiers:
    /// 0. User custom extension rules (categories.cfg)
    /// 1. Curated specialty filenames & ~280 high-precision extensions (AI, 3D/CAD, Dev, etc.)
    /// 2. Full IANA MIME database (mime_guess: 1,000+ extensions)
    /// 3. OS-native lookup (Windows Registry HKCR on Windows / XDG MIME on Linux)
    /// 4. Magic-byte header sniffing (first 512 bytes via GGUF/BLENDER/glTF/infer/UTF-8 text)
    pub fn classify(&mut self, full_path: &Path, filename: &str) -> Category {
        let lower = filename.to_ascii_lowercase();

        if let Some(special) = classify_special_filename(&lower) {
            self.stats.by_curated += 1;
            return special;
        }

        let ext = Path::new(&lower)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("");

        // Tier 0: User custom override
        if !ext.is_empty() {
            if let Some(&cat) = self.custom_rules.get(ext) {
                self.stats.by_custom += 1;
                return cat;
            }
        }

        // Tiers 1–3 (cached per unique extension)
        if !ext.is_empty() {
            let res = if let Some(&cached) = self.ext_cache.get(ext) {
                cached
            } else {
                let computed = self.resolve_extension(ext);
                self.ext_cache.insert(ext.to_string(), computed);
                computed
            };

            match res {
                ExtResolution::Curated(c) => {
                    self.stats.by_curated += 1;
                    return c;
                }
                ExtResolution::Mime(c) => {
                    self.stats.by_mime += 1;
                    return c;
                }
                ExtResolution::OsNative(c) => {
                    self.stats.by_os_lookup += 1;
                    return c;
                }
                ExtResolution::Unknown => {}
            }
        }

        // Tier 4: Magic-byte header sniffing for unknown extensions & extensionless files
        if let Some(cat) = sniff_magic_bytes(full_path) {
            self.stats.by_magic_bytes += 1;
            return cat;
        }

        // Fallback: Other
        self.stats.remaining_other += 1;
        let display_ext = if ext.is_empty() {
            "(none)".to_string()
        } else {
            format!(".{ext}")
        };
        *self.stats.other_extensions.entry(display_ext).or_insert(0) += 1;
        Category::Other
    }

    fn resolve_extension(&self, ext: &str) -> ExtResolution {
        if let Some(c) = classify_curated_ext(ext) {
            return ExtResolution::Curated(c);
        }
        if let Some(mime) = mime_guess::from_ext(ext).first() {
            if let Some(c) = map_mime_str(mime.essence_str()) {
                return ExtResolution::Mime(c);
            }
        }
        if let Some(c) = self.platform.lookup_os_ext_category(ext) {
            return ExtResolution::OsNative(c);
        }
        ExtResolution::Unknown
    }
}

/* ---------------- Persistent Custom Category Rules ---------------- */

pub fn custom_rules_path(config_dir: &Path) -> PathBuf {
    config_dir.join("categories.cfg")
}

pub fn load_custom_rules(config_dir: &Path) -> HashMap<String, Category> {
    let mut map = HashMap::new();
    let Ok(text) = fs::read_to_string(custom_rules_path(config_dir)) else {
        return map;
    };
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((ext_raw, cat_raw)) = line.split_once('=') {
            let ext = ext_raw.trim().trim_start_matches('.').to_ascii_lowercase();
            if !ext.is_empty() {
                if let Some(cat) = Category::from_id_str(cat_raw.trim()) {
                    map.insert(ext, cat);
                }
            }
        }
    }
    map
}

pub fn save_custom_rules(
    config_dir: &Path,
    rules: &HashMap<String, Category>,
) -> Result<(), String> {
    let path = custom_rules_path(config_dir);
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let mut pairs: Vec<(&String, &Category)> = rules.iter().collect();
    pairs.sort_by(|a, b| a.0.cmp(b.0));

    let mut out = String::from("# VEXPL Custom File Extension Rules (ext=category)\n");
    for (ext, cat) in pairs {
        out.push_str(&format!("{ext}={}\n", cat.id_str()));
    }
    fs::write(&path, out).map_err(|e| e.to_string())
}

/* ---------------- Tier 1: Curated Specialty Rules ---------------- */

fn classify_special_filename(lower: &str) -> Option<Category> {
    if matches!(
        lower,
        "dockerfile"
            | "makefile"
            | "gnumakefile"
            | "cmakelists.txt"
            | "justfile"
            | "rakefile"
            | "gemfile"
            | "podfile"
            | "vagrantfile"
            | "procfile"
            | "build"
            | "workspace"
            | "meson.build"
    ) {
        return Some(Category::Code);
    }
    if matches!(
        lower,
        "license"
            | "licence"
            | "copying"
            | "notice"
            | "authors"
            | "contributors"
            | "changelog"
            | "readme"
            | "todo"
    ) || lower.starts_with("readme.")
        || lower.starts_with("license.")
        || lower.starts_with("changelog.")
    {
        return Some(Category::Docs);
    }
    if matches!(
        lower,
        ".gitignore"
            | ".gitattributes"
            | ".gitmodules"
            | ".dockerignore"
            | ".editorconfig"
            | ".env"
            | ".npmrc"
            | ".prettierrc"
            | ".eslintrc"
    ) || lower.starts_with(".env.")
    {
        return Some(Category::Data);
    }
    None
}

fn classify_curated_ext(ext: &str) -> Option<Category> {
    let cat = match ext {
        "py" | "pyi" | "pyx" | "pxd" | "pxi" | "pys" | "pyw" | "ipynb" | "js" | "mjs" | "cjs"
        | "ts" | "mts" | "cts" | "tsx" | "jsx" | "html" | "htm" | "xhtml" | "css" | "scss"
        | "sass" | "less" | "styl" | "vue" | "svelte" | "astro" | "c" | "cc" | "cpp" | "cxx"
        | "c++" | "h" | "hh" | "hpp" | "hxx" | "inl" | "rs" | "go" | "java" | "kt" | "kts"
        | "cs" | "csx" | "fs" | "fsx" | "vb" | "rb" | "erb" | "php" | "lua" | "luau" | "swift"
        | "m" | "mm" | "zig" | "nim" | "v" | "sv" | "svh" | "vhd" | "vhdl" | "ex" | "exs"
        | "erl" | "hrl" | "hs" | "lhs" | "ml" | "mli" | "clj" | "cljs" | "scala" | "dart"
        | "r" | "rmd" | "jl" | "pl" | "pm" | "tcl" | "groovy" | "gradle" | "asm" | "s" | "nasm"
        | "sh" | "bash" | "zsh" | "fish" | "ps1" | "psm1" | "psd1" | "bat" | "cmd" | "vbs"
        | "awk" | "sed" | "sql" | "psql" | "asp" | "aspx" | "jsp" | "glsl" | "vert" | "frag"
        | "comp" | "geom" | "tesc" | "tese" | "wgsl" | "hlsl" | "fx" | "shader" | "cginc"
        | "proto" | "graphql" | "gql" | "tf" | "tfvars" | "hcl" | "nix" | "cmake" | "mk"
        | "mak" | "bzl" | "star" | "wat" | "gd" | "gdscript" | "ahk" | "au3" | "scpt"
        | "applescript" => Category::Code,

        "gguf" | "safetensors" | "ckpt" | "pt" | "pth" | "onnx" | "tflite" | "mlmodel"
        | "mlpackage" | "lora" | "vae" | "ggml" | "pkl" | "pickle" | "h5" | "hdf5" | "pb"
        | "engine" | "trt" | "plan" | "mar" | "model" | "weights" | "caffemodel" | "ncnn"
        | "param" | "openvino" | "coreml" | "mlx" => Category::Models,

        "blend" | "blend1" | "blend2" | "glb" | "gltf" | "stl" | "obj" | "mtl" | "fbx" | "dae"
        | "ply" | "3mf" | "amf" | "step" | "stp" | "iges" | "igs" | "brep" | "scad" | "fcstd"
        | "f3d" | "f3z" | "dxf" | "dwg" | "usd" | "usda" | "usdc" | "usdz" | "abc" | "vrm"
        | "gcode" | "nc" | "tap" | "c4d" | "max" | "3ds" | "ma" | "mb" | "skp" | "skb"
        | "sldprt" | "sldasm" | "slddrw" | "ipt" | "iam" | "catpart" | "catproduct" | "prt"
        | "x_t" | "x_b" | "sat" | "zpr" | "ztl" | "sbs" | "sbsar" | "spp" | "hip" | "hiplc"
        | "bgeo" | "vdb" | "uasset" | "umap" | "unity" | "prefab" | "kicad_pcb" | "kicad_sch"
        | "kicad_pro" | "gbr" | "drl" | "lwo" | "off" => Category::Cad3d,

        "png" | "jpg" | "jpeg" | "jpe" | "jfif" | "webp" | "gif" | "bmp" | "dib" | "svg"
        | "svgz" | "ico" | "cur" | "tif" | "tiff" | "exr" | "hdr" | "psd" | "psb" | "ai"
        | "eps" | "avif" | "heic" | "heif" | "jxl" | "tga" | "dds" | "ktx" | "ktx2" | "qoi"
        | "pcx" | "ppm" | "pgm" | "pbm" | "pnm" | "raw" | "cr2" | "cr3" | "nef" | "arw"
        | "dng" | "orf" | "rw2" | "raf" | "srw" | "xcf" | "kra" | "afphoto" | "afdesign"
        | "fig" | "sketch" | "ase" | "aseprite" => Category::Images,

        "md" | "markdown" | "mdx" | "txt" | "text" | "pdf" | "doc" | "docx" | "docm" | "dotx"
        | "rtf" | "rst" | "adoc" | "asciidoc" | "chm" | "tex" | "bib" | "org" | "odt" | "ods"
        | "odp" | "pages" | "numbers" | "keynote" | "epub" | "mobi" | "azw3" | "djvu"
        | "pptx" | "ppt" | "pptm" | "xlsx" | "xls" | "xlsm" | "xlsb" | "csv" | "tsv" | "log"
        | "logs" | "nfo" | "license" | "apache" | "bsd" | "mit" | "ttf" | "otf" | "woff"
        | "woff2" | "eot" | "fon" | "srt" | "vtt" | "ass" | "ssa" | "sub" => Category::Docs,

        "json" | "jsonc" | "json5" | "jsonl" | "ndjson" | "yaml" | "yml" | "toml" | "ini"
        | "cfg" | "conf" | "config" | "xml" | "xsd" | "xsl" | "xslt" | "plist" | "env"
        | "lock" | "db" | "sqlite" | "sqlite3" | "mdb" | "accdb" | "parquet" | "arrow"
        | "feather" | "avro" | "orc" | "npy" | "npz" | "mat" | "sav" | "dta" | "rds" | "pem"
        | "crt" | "cer" | "der" | "key" | "p12" | "pfx" | "jks" | "pub" | "sig" | "asc"
        | "typed" | "map" | "properties" | "reg" | "inf" | "geojson" | "kml" | "gpx" | "ics"
        | "vcf" | "har" | "pcap" | "pcapng" => Category::Data,

        "mp4" | "m4v" | "mov" | "mkv" | "webm" | "avi" | "wmv" | "flv" | "f4v" | "mpg"
        | "mpeg" | "m2ts" | "ts2" | "vob" | "ogv" | "3gp" | "3g2" | "rmvb" | "asf" | "mp3"
        | "wav" | "wave" | "flac" | "ogg" | "oga" | "m4a" | "aac" | "wma" | "opus" | "aif"
        | "aiff" | "alac" | "ape" | "wv" | "amr" | "ac3" | "dts" | "midi" | "mid" | "sf2"
        | "sfz" | "als" | "flp" | "rpp" | "logicx" | "aup3" | "prproj" | "aep" | "drp" => {
            Category::Media
        }

        "exe" | "dll" | "pyd" | "lib" | "so" | "dylib" | "msi" | "msp" | "msix" | "appx"
        | "app" | "com" | "scr" | "cpl" | "ocx" | "bin" | "o" | "obj2" | "a" | "rlib" | "rmeta"
        | "pdb" | "exp" | "ilk" | "whl" | "egg" | "wasm" | "pyc" | "pyo" | "class" | "jar"
        | "war" | "ear" | "apk" | "aab" | "ipa" | "deb" | "rpm" | "dmg" | "pkg" | "appimage"
        | "sys" | "drv" | "ko" | "elf" | "rom" | "hex" | "uf2" | "vst" | "vst3" | "clap"
        | "lnk" => Category::Binaries,

        "zip" | "tar" | "gz" | "gzip" | "tgz" | "bz2" | "tbz2" | "xz" | "txz" | "zst" | "tzst"
        | "lz4" | "lzma" | "7z" | "rar" | "cab" | "arj" | "lzh" | "ace" | "cpio" | "iso"
        | "img" | "vhdx" | "vmdk" | "qcow2" | "wim" | "esd" | "nupkg" | "vsix" | "crx"
        | "xpi" => Category::Archives,

        _ => return None,
    };
    Some(cat)
}

pub fn map_mime_str(mime: &str) -> Option<Category> {
    let m = mime.trim().to_ascii_lowercase();
    let (ty, sub) = m.split_once('/')?;

    match ty {
        "image" => Some(Category::Images),
        "video" | "audio" => Some(Category::Media),
        "model" => Some(Category::Cad3d),
        "font" => Some(Category::Docs),
        "text" => {
            if sub.contains("javascript")
                || sub.contains("ecmascript")
                || sub.contains("typescript")
                || sub.contains("html")
                || sub.contains("css")
                || sub.contains("x-c")
                || sub.contains("x-python")
                || sub.contains("x-java")
                || sub.contains("x-rust")
                || sub.contains("x-go")
                || sub.contains("x-script")
                || sub.contains("x-shell")
                || sub.contains("x-sh")
                || sub.contains("x-perl")
                || sub.contains("x-ruby")
                || sub.contains("x-php")
                || sub.contains("x-lua")
                || sub.contains("x-sql")
            {
                Some(Category::Code)
            } else if sub.contains("xml")
                || sub.contains("yaml")
                || sub.contains("toml")
                || sub.contains("json")
            {
                Some(Category::Data)
            } else {
                Some(Category::Docs)
            }
        }
        "application" => {
            if sub.contains("zip")
                || sub.contains("gzip")
                || sub.contains("x-tar")
                || sub.contains("7z")
                || sub.contains("rar")
                || sub.contains("bzip")
                || sub.contains("x-xz")
                || sub.contains("zstd")
                || sub.contains("compressed")
                || sub.contains("archive")
                || sub.contains("iso9660")
                || sub.contains("cab")
            {
                Some(Category::Archives)
            } else if sub.contains("pdf")
                || sub.contains("msword")
                || sub.contains("officedocument")
                || sub.contains("ms-excel")
                || sub.contains("ms-powerpoint")
                || sub.contains("opendocument")
                || sub.contains("rtf")
                || sub.contains("epub")
                || sub.contains("postscript")
                || sub.contains("x-tex")
                || sub.contains("font")
            {
                Some(Category::Docs)
            } else if sub.contains("json")
                || sub.contains("xml")
                || sub.contains("yaml")
                || sub.contains("toml")
                || sub.contains("sqlite")
                || sub.contains("sql")
                || sub.contains("protobuf")
                || sub.contains("pkcs")
                || sub.contains("x509")
                || sub.contains("pgp")
            {
                Some(Category::Data)
            } else if sub.contains("javascript")
                || sub.contains("ecmascript")
                || sub.contains("typescript")
                || sub.contains("x-httpd-php")
                || sub.contains("x-sh")
                || sub.contains("x-csh")
                || sub.contains("x-perl")
                || sub.contains("x-python")
                || sub.contains("x-ruby")
                || sub.contains("x-tcl")
            {
                Some(Category::Code)
            } else if sub.contains("x-msdownload")
                || sub.contains("x-dosexec")
                || sub.contains("x-executable")
                || sub.contains("x-sharedlib")
                || sub.contains("x-elf")
                || sub.contains("x-mach-binary")
                || sub.contains("wasm")
                || sub.contains("java-archive")
                || sub.contains("x-msi")
                || sub.contains("android.package")
            {
                Some(Category::Binaries)
            } else if sub.contains("ogg") || sub.contains("mp4") || sub.contains("mxf") {
                Some(Category::Media)
            } else {
                None
            }
        }
        _ => None,
    }
}

fn sniff_magic_bytes(path: &Path) -> Option<Category> {
    let mut f = File::open(path).ok()?;
    let mut buf = [0u8; 512];
    let n = f.read(&mut buf).ok()?;
    if n == 0 {
        return None;
    }
    let slice = &buf[..n];

    if slice.starts_with(b"GGUF") {
        return Some(Category::Models);
    }
    if slice.starts_with(b"BLENDER") || slice.starts_with(b"glTF") {
        return Some(Category::Cad3d);
    }
    if slice.starts_with(b"SQLite format 3\0") {
        return Some(Category::Data);
    }
    if slice.starts_with(b"#!") {
        return Some(Category::Code);
    }

    if let Some(kind) = infer::get(slice) {
        if let Some(c) = map_mime_str(kind.mime_type()) {
            return Some(c);
        }
        match kind.matcher_type() {
            infer::MatcherType::Image => return Some(Category::Images),
            infer::MatcherType::Video | infer::MatcherType::Audio => return Some(Category::Media),
            infer::MatcherType::Archive => return Some(Category::Archives),
            infer::MatcherType::Doc | infer::MatcherType::Book | infer::MatcherType::Font => {
                return Some(Category::Docs)
            }
            infer::MatcherType::App => return Some(Category::Binaries),
            infer::MatcherType::Text => return Some(Category::Docs),
            _ => {}
        }
    }

    if !slice.contains(&0) {
        if let Ok(text) = std::str::from_utf8(slice) {
            let trimmed = text.trim_start();
            let lower_head: String = trimmed
                .chars()
                .take(64)
                .collect::<String>()
                .to_ascii_lowercase();
            if lower_head.starts_with("<!doctype html") || lower_head.starts_with("<html") {
                return Some(Category::Code);
            }
            if lower_head.starts_with("<svg") {
                return Some(Category::Images);
            }
            if lower_head.starts_with("<?xml")
                || trimmed.starts_with("{\"")
                || trimmed.starts_with("{\n")
                || trimmed.starts_with("{\r")
                || trimmed.starts_with("[{\"")
            {
                return Some(Category::Data);
            }

            let total = text.chars().count();
            if total >= 4 {
                let printable = text
                    .chars()
                    .filter(|c| !c.is_control() || matches!(c, '\n' | '\r' | '\t'))
                    .count();
                if printable * 100 / total >= 92 {
                    return Some(Category::Docs);
                }
            }
        }
    }

    None
}
