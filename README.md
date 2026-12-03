# HW Sensors — REST API de métriques machine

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
    cpu-metrics-url: http://192.168.1.30:1081/metrics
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
