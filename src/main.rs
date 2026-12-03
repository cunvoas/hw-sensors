use actix_web::{get, App, HttpResponse, HttpServer, Responder};
use serde::Serialize;
use serde_json::Value;
use std::process::Command;

#[derive(Serialize)]
struct Metrics {
    cpu_temperature: Option<f64>,
    ram: MemoryInfo,
    disk: DiskInfo,
    ambient_temperature: Option<f64>,
    advice: Option<Advice>,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Advice {
    Shutdown,
    LimitCalculations,
}

#[derive(Serialize)]
struct MemoryInfo {
    total_kb: u64,
    available_kb: u64,
    used_percent: f64,
}

#[derive(Serialize)]
struct DiskInfo {
    total_bytes: u64,
    available_bytes: u64,
    used_percent: f64,
}

#[get("/metrics")]
async fn get_metrics() -> impl Responder {
    let sensor_data = get_sensor_data();
    let all_temps = extract_temperatures(&sensor_data);

    let cpu_temperature = all_temps
        .iter()
        .filter(|(name, _)| {
            let chip = name.split('/').next().unwrap_or("");
            chip.contains("coretemp") || chip.contains("k10temp") || chip.contains("cpu_thermal")
        })
        .map(|(_, t)| *t)
        .max_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));

    let ambient_temperature = all_temps
        .iter()
        .find(|(name, _)| {
            name.contains("acpitz") || name.contains("nct") || name.contains("it87")
        })
        .map(|(_, t)| *t);

    let ram_info = get_ram_info();
    let disk_info = get_disk_info();

    let advice = compute_advice(cpu_temperature, ambient_temperature, &ram_info, &disk_info);

    let metrics = Metrics {
        cpu_temperature,
        ram: ram_info,
        disk: disk_info,
        ambient_temperature,
        advice,
    };

    HttpResponse::Ok().json(metrics)
}

fn get_sensor_data() -> Value {
    Command::new("sensors")
        .arg("-j")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or(Value::Null)
}

fn extract_temperatures(sensors: &Value) -> Vec<(String, f64)> {
    let mut temps = Vec::new();
    if let Some(obj) = sensors.as_object() {
        for (chip, chip_data) in obj {
            if let Some(chip_obj) = chip_data.as_object() {
                for (feature, feature_data) in chip_obj {
                    if feature == "Adapter" {
                        continue;
                    }
                    if let Some(feature_obj) = feature_data.as_object() {
                        for (key, val) in feature_obj {
                            if key.starts_with("temp") && key.ends_with("_input") {
                                if let Some(t) = val.as_f64() {
                                    if t > -50.0 && t < 200.0 {
                                        temps.push((format!("{chip}/{feature}"), t));
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    temps
}

fn get_ram_info() -> MemoryInfo {
    let content = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let mut total_kb = 0;
    let mut available_kb = 0;

    for line in content.lines() {
        if let Some(v) = parse_meminfo_line(line, "MemTotal:") {
            total_kb = v;
        } else if let Some(v) = parse_meminfo_line(line, "MemAvailable:") {
            available_kb = v;
        }
    }

    let used_percent = if total_kb > 0 {
        ((total_kb - available_kb) as f64 / total_kb as f64) * 100.0
    } else {
        0.0
    };

    MemoryInfo {
        total_kb,
        available_kb,
        used_percent,
    }
}

fn parse_meminfo_line(line: &str, prefix: &str) -> Option<u64> {
    if line.starts_with(prefix) {
        line.split_whitespace().nth(1)?.parse().ok()
    } else {
        None
    }
}

fn get_disk_info() -> DiskInfo {
    let cpath = std::ffi::CString::new("/").unwrap();
    unsafe {
        let mut stat: libc::statvfs = std::mem::zeroed();
        if libc::statvfs(cpath.as_ptr(), &mut stat) == 0 {
            let total = stat.f_blocks as u64 * stat.f_frsize as u64;
            let available = stat.f_bavail as u64 * stat.f_frsize as u64;
            let used_percent = if total > 0 {
                ((total - available) as f64 / total as f64) * 100.0
            } else {
                0.0
            };
            return DiskInfo {
                total_bytes: total,
                available_bytes: available,
                used_percent,
            };
        }
    }
    DiskInfo {
        total_bytes: 0,
        available_bytes: 0,
        used_percent: 0.0,
    }
}

fn cpu_threshold(var: &str, default: f64) -> f64 {
    std::env::var(var).ok().and_then(|v| v.parse().ok()).unwrap_or(default)
}

fn compute_advice(
    cpu_temp: Option<f64>,
    ambient_temp: Option<f64>,
    ram: &MemoryInfo,
    disk: &DiskInfo,
) -> Option<Advice> {
    let cpu_ok = cpu_temp.map_or(true, |t| t < cpu_threshold("CPU_SHUTDOWN_TEMP", 95.0));
    let ambient_ok = ambient_temp.map_or(true, |t| t < 55.0);

    if !cpu_ok || !ambient_ok {
        return Some(Advice::Shutdown);
    }

    let cpu_warn = cpu_temp.map_or(false, |t| t >= cpu_threshold("CPU_WARN_TEMP", 85.0));
    let ambient_warn = ambient_temp.map_or(false, |t| t >= 40.0);
    let ram_warn = ram.used_percent >= 90.0;
    let disk_warn = disk.used_percent >= 95.0;

    if cpu_warn || ambient_warn || ram_warn || disk_warn {
        return Some(Advice::LimitCalculations);
    }

    None
}

#[actix_web::main]
async fn main() -> std::io::Result<()> {
    let port: u16 = std::env::var("HW_SENSORS_PORT")
        .or_else(|_| std::env::var("PORT"))
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(8080);

    println!("HW Sensors API starting on http://0.0.0.0:{port}");
    HttpServer::new(|| App::new().service(get_metrics))
        .bind(("0.0.0.0", port))?
        .run()
        .await
}
