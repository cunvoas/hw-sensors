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
| `"shutdown"` | CPU ≥ 85°C **\|** ambiant ≥ 55°C | Critique |
| `"limit_calculations"` | CPU ≥ 70°C **\|** ambiant ≥ 40°C **\|** RAM ≥ 90% **\|** disque ≥ 95% | Avertissement |
| `null` | Aucun seuil atteint | OK |

Fonction `compute_advice()` in `src/main.rs:170`.

## Lancer

```bash
cargo run
# → http://0.0.0.0:8080
```

Prérequis : `lm-sensors` installé et configuré (`sensors-detect`).

## Dépendances (Cargo.toml)

```
actix-web 4.14
serde 1 (derive)
serde_json 1
libc 0.2
```
