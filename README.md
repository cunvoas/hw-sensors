# HW Sensors — REST API de métriques machine


## pré-requis

Ce microservice est un wrapper de **lm-sensors** pour exposer la température de l'hôte aux conteneurs Docker et fait office clim lowtech 🥵. Quand il fait trop chaud, on fait une pause !

```shell
sudo apt install lm-sensors
```

## Stack
- Rust edition 2024
- Actix-web 4.14 (HTTP)
- Serde/Serde_json (JSON)
- libc (statvfs pour disque)

## Endpoint

`GET /metrics` → `http://0.0.0.0:8080/metrics`

```json
{
  "cpu_temperature": 45.0,
  "ram": {
    "total_kb": 16252912,
    "available_kb": 8234567,
    "used_percent": 49.3
  },
  "disk": {
    "total_bytes": 500107862016,
    "available_bytes": 250053931008,
    "used_percent": 50.0
  },
  "ambient_temperature": 27.0,
  "advice": null
}
```

## Sources par métrique

| Champ | Source | Implémentation |
|---|---|---|
| `cpu_temperature` | `sensors -j` | Parse JSON, cherche chips `coretemp`, `k10temp`, `Package`, `cpu` |
| `ambient_temperature` | `sensors -j` | Parse JSON, cherche chips `acpitz`, `nct`, `it87` |
| `ram.*` | `/proc/meminfo` | Lit `MemTotal` + `MemAvailable`, calcule `used_percent` |
| `disk.*` | `statvfs("/")` via libc | Appel syscall POSIX, retourne bytes |
| `advice` | calcul seuils | Voir ci-dessous |

## Algorithme `advice`

Priorité décroissante. Premier match gagne.

| `advice` | Déclencheurs | Seuil |
|---|---|---|
| `"shutdown"` | CPU ≥ 95°C **\|** ambiant ≥ 55°C | Critique |
| `"limit_calculations"` | CPU ≥ 85°C **\|** ambiant ≥ 40°C **\|** RAM ≥ 90% **\|** disque ≥ 95% | Avertissement |

Seuils CPU calibrés pour l'Intel Core 7 240H (TjMax 100 °C, TDP 45 W, Turbo jusqu'à 115 W) : un pic à 80–92 °C en charge batch est normal avant montée du ventilateur.

### Préconisations par matériel

| Matériel | Capteur Linux | TjMax / limite constructeur | `limit_calculations` (warn) | `shutdown` (critique) | `cpu-temp-threshold` (Java) |
|---|---|---|---|---|---|
| Raspberry Pi 4 (BCM2711) | `cpu_thermal` | 80 °C throttling, 85 °C max | 70 °C | 80 °C | 70 |
| Intel N-series (N100, N305…) | `coretemp` | 105 °C | 85 °C | 95 °C | 85 |
| Intel H-series (Core Ultra 200H, ex. Core 7 240H) | `coretemp` | 105 °C (T_sensor max, datasheet) | 85 °C | 95 °C | 85 |
| Mini PC AMD (Ryzen mobile, Zen 4) | `k10temp` (Tctl) | 100 °C (Tjmax, AMD) | 85 °C | 95 °C | 85 |

### Référence TjMax par CPU

| CPU | Température max constructeur | Source |
|---|---|---|
| Intel N100 | 105 °C | [ARK Intel N100](https://www.intel.com/content/www/us/en/products/sku/231803/intel-processor-n100-6m-cache-up-to-3-40-ghz/specifications.html) |
| Intel Core i3-N305 | 105 °C | [ARK Intel i3-N305](https://www.intel.com/content/www/us/en/products/sku/231805/intel-core-i3n305-processor-6m-cache-up-to-3-80-ghz/specifications.html) |
| Intel Core Ultra 200H (ex. 285H) | 105 °C (T_sensor max, datasheet) ; 110 °C annoncé sur ARK pour 285H | [Datasheet 200H/200U](https://cdrdv2-public.intel.com/842704/842704-002.pdf) ; [ARK 285H](https://www.intel.com/content/www/us/en/products/sku/241747/intel-core-ultra-9-processor-285h-24m-cache-up-to-5-40-ghz/specifications.html) |
| Intel Core 7 240H | non trouvé dans les sources : à vérifier sur ARK | [Intel ARK](https://ark.intel.com) |
| AMD Ryzen 7 8845HS (Zen 4) | 100 °C (Tjmax) | [AMD 8845HS](https://www.amd.com/en/products/processors/laptop/ryzen/8000-series/amd-ryzen-7-8845hs.html) |

Référence générale Intel : [Information about Temperature for Intel Processors](https://www.intel.com/content/www/us/en/support/articles/000005597/processors.html).

Les lignes Raspberry Pi 4 et Intel 240H ne sont pas vérifiées. Le 285H affiche 110 °C sur ARK, la datasheet 200H indique 105 °C : utiliser la valeur la plus basse pour régler les seuils.

Le Raspberry Pi est supporté : la sonde `cpu_thermal` est lue. Les seuils CPU se règlent par variables d'environnement (défauts 85/95, adaptés au 240H) :

| Variable | Défaut | 240H (Proxmox) | Raspberry Pi |
|---|---|---|---|
| `CPU_WARN_TEMP` | 85 | 85 | 70 |
| `CPU_SHUTDOWN_TEMP` | 95 | 95 | 80 |

Le Pi a un throttling dès 80 °C : `CPU_SHUTDOWN_TEMP=80` déclenche donc `shutdown` au moment où il commence à brider.
| `null` | Aucun seuil atteint | OK |

Fonction `compute_advice()` in `src/main.rs:170`.

## Lancer

```bash
cargo run
# → http://0.0.0.0:8080
```

Prérequis : `lm-sensors` installé et configuré (`sensors-detect`).

## Utilisation par `geoservice-isochrone-v2`

Le service Java `CpuTemperatureService`, dans
`src/main/java/com/github/cunvoas/geoserviceisochrone/service/compute`, interroge
`GET /metrics` avant les traitements batch `processShapes` et `processCarres`.
Il compare `cpu_temperature` au seuil configuré (`75 °C` par défaut, à relever à `85` pour le 240H). Si le
seuil est dépassé, le traitement est différé. Si l'endpoint est inaccessible ou
sa réponse invalide, le batch continue.

```mermaid
flowchart LR
    subgraph HOST[Hôte Proxmox]
        Sensors["sensors -j<br/>(lm-sensors)"]
        HW["Service REST Rust hw-sensors<br/>:1081/metrics"]
        Sensors -->|"lecture capteurs"| HW
    end
    subgraph VM[VM Proxmox]
        subgraph DOCKER[Docker]
            Java["geoservice-isochrone-v2<br/>application Java"]
            Batch["processShapes / processCarres"]
            Java --> Batch
        end
    end
    Java -- "HTTP GET /metrics<br/>cpu-metrics-url" --> HW
    HW -- "réponse REST JSON" --> Java
    Java -. "température > seuil : batch différé" .-> Batch
```

Configurer l'URL de l'API Rust depuis la VM (adresse joignable de l'hôte
Proxmox et port publié/ouvert) :

```yaml
application:
  feature-flipping:
    cpu-metrics-url: http://192.168.8.21:1081/metrics
    cpu-metrics-timeout-ms: 2000
    cpu-temp-threshold: 85
```

Ces propriétés Spring peuvent aussi être fournies avec les variables
d'environnement `APPLICATION_FEATURE_FLIPPING_CPU_METRICS_URL`,
`APPLICATION_FEATURE_FLIPPING_CPU_METRICS_TIMEOUT_MS` et
`APPLICATION_FEATURE_FLIPPING_CPU_TEMP_THRESHOLD`.

L'API Rust est un service REST autonome : elle exécute `sensors -j`, construit
sa réponse JSON puis la renvoie au client Java. Elle ne dépend pas de Prometheus.

`CpuTemperatureService.isCpuOverheated()` lit le champ JSON `cpu_temperature`
de la réponse (parsing Jackson, sans dépendance ajoutée). Si le champ est absent,
`null`, ou si l'appel échoue, la méthode renvoie `false`.

## Dépendances (Cargo.toml)

```
actix-web 4.14
serde 1 (derive)
serde_json 1
libc 0.2
```
