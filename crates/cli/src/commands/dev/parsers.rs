use super::scanner::DiscoveredPackage;
use serde_json::Value;
use std::path::Path;

/// Priority order for sorting scripts in interactive prompts and completions
const SCRIPT_PRIORITY: &[&str] = &[
    "dev",
    "start",
    "serve",
    "preview",
    "build",
    "lint",
    "typecheck",
    "test",
];

pub(super) fn parse_directory_project(root: &Path, dir: &Path) -> Option<DiscoveredPackage> {
    let pkg_json_path = dir.join("package.json");
    if pkg_json_path.is_file()
        && let Some(pkg) = parse_package_json(root, dir, &pkg_json_path)
    {
        return Some(pkg);
    }

    let cargo_toml_path = dir.join("Cargo.toml");
    if cargo_toml_path.is_file()
        && let Some(pkg) = parse_cargo_toml(root, dir, &cargo_toml_path)
    {
        return Some(pkg);
    }

    let pom_xml_path = dir.join("pom.xml");
    if pom_xml_path.is_file()
        && let Some(pkg) = parse_pom_xml(root, dir, &pom_xml_path)
    {
        return Some(pkg);
    }

    for gradle_file in &["build.gradle", "build.gradle.kts"] {
        let gradle_path = dir.join(gradle_file);
        if gradle_path.is_file()
            && let Some(pkg) = parse_gradle_build(root, dir, &gradle_path)
        {
            return Some(pkg);
        }
    }

    for compose_file in &[
        "docker-compose.yml",
        "docker-compose.yaml",
        "compose.yml",
        "compose.yaml",
    ] {
        let compose_path = dir.join(compose_file);
        if compose_path.is_file()
            && let Some(pkg) = parse_docker_compose(root, dir, compose_file)
        {
            return Some(pkg);
        }
    }

    None
}

fn compute_rel_id(root: &Path, dir: &Path) -> String {
    dir.strip_prefix(root)
        .ok()
        .and_then(|rel| {
            let s = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/");
            if s.is_empty() { None } else { Some(s) }
        })
        .unwrap_or_else(|| {
            dir.file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(".")
                .to_string()
        })
}

fn parse_cargo_toml(root: &Path, dir: &Path, cargo_path: &Path) -> Option<DiscoveredPackage> {
    let content = std::fs::read_to_string(cargo_path).ok()?;
    if !content.contains("[package]") {
        return None;
    }
    let has_bin = dir.join("src").join("main.rs").is_file() || content.contains("[[bin]]");
    if !has_bin {
        return None;
    }

    let name = content.lines().find_map(|line| {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("name") {
            let rest = rest.trim_start();
            if let Some(val) = rest.strip_prefix('=') {
                return Some(val.trim().trim_matches('"').trim_matches('\'').to_string());
            }
        }
        None
    });

    let scripts = vec![
        ("dev".to_string(), "cargo run".to_string()),
        ("check".to_string(), "cargo check".to_string()),
        ("test".to_string(), "cargo test".to_string()),
        ("build".to_string(), "cargo build --release".to_string()),
        ("clippy".to_string(), "cargo clippy".to_string()),
    ];

    Some(DiscoveredPackage {
        id: compute_rel_id(root, dir),
        name,
        dir: dir.to_path_buf(),
        package_manager: "cargo".to_string(),
        framework: Some("Rust".to_string()),
        scripts,
    })
}

pub fn extract_xml_tag_value(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{}>", tag);
    let close = format!("</{}>", tag);
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&close)? + start;
    let val = xml[start..end].trim();
    if val.is_empty() || val.starts_with("${") {
        None
    } else {
        Some(val.to_string())
    }
}

pub fn normalize_java_version(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed == "1.8" || trimmed == "8" {
        Some("8".to_string())
    } else if trimmed == "11" || trimmed == "17" || trimmed == "21" || trimmed == "22" {
        Some(trimmed.to_string())
    } else {
        None
    }
}

fn parse_pom_xml(root: &Path, dir: &Path, pom_path: &Path) -> Option<DiscoveredPackage> {
    let content = std::fs::read_to_string(pom_path).ok()?;
    let is_spring_boot = content.contains("spring-boot");
    let is_pom_packaging = content.contains("<packaging>pom</packaging>");
    if is_pom_packaging && !is_spring_boot {
        return None;
    }

    let name = extract_xml_tag_value(&content, "artifactId");
    let raw_java = extract_xml_tag_value(&content, "java.version")
        .or_else(|| extract_xml_tag_value(&content, "maven.compiler.release"))
        .or_else(|| extract_xml_tag_value(&content, "maven.compiler.source"));
    let java_ver = raw_java.as_deref().and_then(normalize_java_version);

    let fw = match (is_spring_boot, java_ver) {
        (true, Some(v)) => format!("Spring Boot (JDK {})", v),
        (true, None) => "Spring Boot".to_string(),
        (false, Some(v)) => format!("Maven (JDK {})", v),
        (false, None) => "Maven".to_string(),
    };

    let pm = if dir.join("mvnw.cmd").is_file() || dir.join("mvnw").is_file() {
        "mvnw".to_string()
    } else {
        "mvn".to_string()
    };

    let mut scripts = Vec::new();
    if is_spring_boot {
        scripts.push(("dev".to_string(), "spring-boot:run".to_string()));
    }
    scripts.push(("build".to_string(), "clean package -DskipTests".to_string()));
    scripts.push(("compile".to_string(), "test-compile".to_string()));
    scripts.push(("test".to_string(), "test".to_string()));

    Some(DiscoveredPackage {
        id: compute_rel_id(root, dir),
        name,
        dir: dir.to_path_buf(),
        package_manager: pm,
        framework: Some(fw),
        scripts,
    })
}

fn parse_gradle_build(root: &Path, dir: &Path, gradle_path: &Path) -> Option<DiscoveredPackage> {
    let content = std::fs::read_to_string(gradle_path).ok()?;
    let is_spring_boot =
        content.contains("org.springframework.boot") || content.contains("bootRun");
    let is_app = is_spring_boot || content.contains("application");
    if !is_app {
        return None;
    }

    let pm = if dir.join("gradlew.bat").is_file() || dir.join("gradlew").is_file() {
        "gradlew".to_string()
    } else {
        "gradle".to_string()
    };

    let fw = if is_spring_boot {
        "Spring Boot".to_string()
    } else {
        "Gradle".to_string()
    };

    let mut scripts = Vec::new();
    if is_spring_boot {
        scripts.push(("dev".to_string(), "bootRun".to_string()));
    } else {
        scripts.push(("dev".to_string(), "run".to_string()));
    }
    scripts.push(("build".to_string(), "assemble".to_string()));
    scripts.push(("test".to_string(), "test".to_string()));

    let name = dir
        .file_name()
        .and_then(|n| n.to_str())
        .map(|s| s.to_string());

    Some(DiscoveredPackage {
        id: compute_rel_id(root, dir),
        name,
        dir: dir.to_path_buf(),
        package_manager: pm,
        framework: Some(fw),
        scripts,
    })
}

fn parse_docker_compose(root: &Path, dir: &Path, compose_file: &str) -> Option<DiscoveredPackage> {
    let name = dir
        .file_name()
        .and_then(|n| n.to_str())
        .map(|s| s.to_string());

    let scripts = vec![
        (
            "up".to_string(),
            format!("docker compose -f {} up", compose_file),
        ),
        (
            "up-d".to_string(),
            format!("docker compose -f {} up -d", compose_file),
        ),
        (
            "down".to_string(),
            format!("docker compose -f {} down", compose_file),
        ),
        (
            "logs".to_string(),
            format!("docker compose -f {} logs -f", compose_file),
        ),
        (
            "ps".to_string(),
            format!("docker compose -f {} ps", compose_file),
        ),
    ];

    Some(DiscoveredPackage {
        id: compute_rel_id(root, dir),
        name,
        dir: dir.to_path_buf(),
        package_manager: "docker".to_string(),
        framework: Some("Docker Compose".to_string()),
        scripts,
    })
}

fn parse_package_json(root: &Path, dir: &Path, pkg_json_path: &Path) -> Option<DiscoveredPackage> {
    let content = std::fs::read_to_string(pkg_json_path).ok()?;
    let json: Value = serde_json::from_str(&content).ok()?;

    let scripts_obj = json.get("scripts")?.as_object()?;
    if scripts_obj.is_empty() {
        return None;
    }

    let mut scripts: Vec<(String, String)> = scripts_obj
        .iter()
        .filter_map(|(k, v)| v.as_str().map(|cmd| (k.clone(), cmd.to_string())))
        .collect();

    if scripts.is_empty() {
        return None;
    }

    // Sort scripts by priority (`dev`, `start`, `serve`, `preview`, `build`, `lint`, `test`, then alphabetical)
    scripts.sort_by(|(a, _), (b, _)| {
        let pa = SCRIPT_PRIORITY
            .iter()
            .position(|p| *p == a.as_str())
            .unwrap_or(usize::MAX);
        let pb = SCRIPT_PRIORITY
            .iter()
            .position(|p| *p == b.as_str())
            .unwrap_or(usize::MAX);
        pa.cmp(&pb).then_with(|| a.cmp(b))
    });

    let name = json
        .get("name")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    let package_manager = detect_package_manager(&json, dir, root);
    let framework = detect_framework(&json, &scripts);

    Some(DiscoveredPackage {
        id: compute_rel_id(root, dir),
        name,
        dir: dir.to_path_buf(),
        package_manager,
        framework,
        scripts,
    })
}

fn detect_package_manager(json: &Value, dir: &Path, root: &Path) -> String {
    if let Some(pm_field) = json.get("packageManager").and_then(|v| v.as_str()) {
        let pm_lower = pm_field.to_lowercase();
        for candidate in ["pnpm", "bun", "yarn", "npm"] {
            if pm_lower.starts_with(candidate) {
                return candidate.to_string();
            }
        }
    }

    let mut cursor = Some(dir);
    while let Some(curr) = cursor {
        if curr.join("pnpm-lock.yaml").is_file() || curr.join("pnpm-workspace.yaml").is_file() {
            return "pnpm".to_string();
        }
        if curr.join("bun.lockb").is_file() || curr.join("bun.lock").is_file() {
            return "bun".to_string();
        }
        if curr.join("yarn.lock").is_file() {
            return "yarn".to_string();
        }
        if curr.join("package-lock.json").is_file() {
            return "npm".to_string();
        }
        if curr == root {
            break;
        }
        cursor = curr.parent();
    }

    "npm".to_string()
}

fn detect_framework(json: &Value, scripts: &[(String, String)]) -> Option<String> {
    let has_dep = |dep_name: &str| -> bool {
        for section in &["dependencies", "devDependencies"] {
            if let Some(obj) = json.get(*section).and_then(|v| v.as_object())
                && obj.contains_key(dep_name)
            {
                return true;
            }
        }
        false
    };

    const DEP_RULES: &[(&[&str], &str)] = &[
        (&["next"], "Next.js"),
        (&["nuxt"], "Nuxt"),
        (&["astro"], "Astro"),
        (&["@sveltejs/kit", "svelte"], "Svelte"),
        (&["@remix-run/dev", "@react-router/dev"], "Remix"),
        (&["wxt", "plasmo"], "Extension"),
        (&["electron"], "Electron"),
        (&["vite"], "Vite"),
        (&["@angular/core"], "Angular"),
        (&["vue", "@vue/cli-service"], "Vue"),
        (&["react-scripts", "react"], "React"),
    ];
    for &(deps, framework) in DEP_RULES {
        if deps.iter().any(|dep| has_dep(dep)) {
            return Some((*framework).to_string());
        }
    }

    const SCRIPT_RULES: &[(&str, &str)] = &[
        ("next ", "Next.js"),
        ("nuxt ", "Nuxt"),
        ("astro ", "Astro"),
        ("vite", "Vite"),
    ];
    for (_, cmd) in scripts {
        let c = cmd.to_lowercase();
        for &(needle, framework) in SCRIPT_RULES {
            if c.contains(needle) {
                return Some((*framework).to_string());
            }
        }
    }

    None
}
