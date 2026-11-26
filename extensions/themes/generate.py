"""Génère les thèmes maison (Rose, Sauge, Minuit) et vérifie leurs contrastes (WCAG AA).

Calcul de données seulement : `python3 -I extensions/themes/generate.py extensions/themes`
réécrit chaque `<id>/bobine.json` et `<id>/theme.json`, puis affiche les contrastes clés
(texte sur fond, texte d'accent, blanc sur bouton plein). Un thème se règle ICI, jamais à la main
dans son JSON. Validation finale : `cargo run -p editor-extensions --example check -- <dossier>`.
"""
import json, math, os, sys
OUT = sys.argv[1]

def oklch_to_srgb(L, C, h):
    a = C*math.cos(math.radians(h)); b = C*math.sin(math.radians(h))
    l_ = L + 0.3963377774*a + 0.2158037573*b
    m_ = L - 0.1055613458*a - 0.0638541728*b
    s_ = L - 0.0894841775*a - 1.2914855480*b
    l, m, s = l_**3, m_**3, s_**3
    r = 4.0767416621*l - 3.3077115913*m + 0.2309699292*s
    g = -1.2684380046*l + 2.6097574011*m - 0.3413193965*s
    bb = -0.0041960863*l - 0.7034186147*m + 1.7076147010*s
    return [min(1, max(0, x)) for x in (r, g, bb)]  # linéaire

def lum(rgb_lin):
    r, g, b = rgb_lin
    return 0.2126*r + 0.7152*g + 0.0722*b

def contrast(c1, c2):
    a, b = lum(oklch_to_srgb(*c1)), lum(oklch_to_srgb(*c2))
    return (max(a, b)+0.05)/(min(a, b)+0.05)

def ok(L, C, h, alpha=None):
    s = f"oklch({L:g}% {C:g} {h:g}"
    return s + (f" / {alpha:g})" if alpha is not None else ")")

# Échelle d'accent, mêmes luminosités que la palette « bobine » de la marque.
LS = [97.1, 93.6, 88.5, 81.4, 71.5, 64.8, 58.8, 51.1, 44.4, 39.6, 25.8]
STEPS = [50, 100, 200, 300, 400, 500, 600, 700, 800, 900, 950]

THEMES = {
  "genez.rose": dict(name={"fr": "Rose", "en": "Rose"},
    description={"fr": "Accent rose et gris rosés, en clair comme en sombre.", "en": "Pink accent and rosy grays, light and dark."},
    hue=354, chroma=[0.013, 0.032, 0.062, 0.108, 0.165, 0.2, 0.2, 0.178, 0.152, 0.13, 0.08],
    gray_dark=(354, 0.014), gray_light=(354, 0.012)),
  "genez.sauge": dict(name={"fr": "Sauge", "en": "Sage"},
    description={"fr": "Vert sauge apaisé, gris verdis, pour les longues sessions.", "en": "Calm sage green and green-tinted grays, for long sessions."},
    hue=158, chroma=[0.012, 0.028, 0.05, 0.08, 0.11, 0.125, 0.12, 0.105, 0.09, 0.077, 0.048], text_step=8,
    gray_dark=(158, 0.01), gray_light=(130, 0.01)),
  "genez.minuit": dict(name={"fr": "Minuit", "en": "Midnight"},
    description={"fr": "Bleu indigo et gris froids : une nuit profonde en sombre, un ciel pâle en clair.", "en": "Indigo blue and cool grays: deep night in dark, pale sky in light."},
    hue=266, chroma=[0.014, 0.032, 0.058, 0.1, 0.15, 0.18, 0.19, 0.175, 0.15, 0.122, 0.075],
    gray_dark=(262, 0.018), gray_light=(255, 0.012)),
}

# Rouge d'erreur de la marque : un thème change l'accent, jamais le sens des couleurs.
DANGER_DARK = {"--color-danger": "oklch(64.8% 0.238 21.6)", "--color-danger-fg": "oklch(81.4% 0.106 15.8)"}
DANGER_LIGHT = {"--color-danger": "oklch(58.8% 0.238 23.6)", "--color-danger-fg": "oklch(51.1% 0.206 23.8)"}

report = []
for tid, t in THEMES.items():
    h = t["hue"]
    palette = {f"--color-bobine-{s}": ok(L, c, h) for s, L, c in zip(STEPS, LS, t["chroma"])}
    gh, gc = t["gray_dark"]
    # Bouton plein un cran plus sombre : texte blanc lisible (AA) quel que soit la teinte.
    solid_dark = {"--color-accent-solid": "var(--color-bobine-700)", "--color-accent-solid-hover": "var(--color-bobine-600)",
                  "--color-accent-solid-pressed": "var(--color-bobine-800)"}
    dark = {"--gray-hue": str(gh), "--gray-chroma": f"{gc:g}", **palette, **DANGER_DARK, **solid_dark}
    lh, lc = t["gray_light"]
    # Sur papier clair, l'accent (texte et bouton) descend d'un cran : contraste AA.
    # Un vert est plus lumineux qu'un rouge de même L : son texte d'accent descend d'un cran de plus.
    text = t.get("text_step", 7)
    accent_light = {"--color-accent": f"var(--color-bobine-{STEPS[text]})", "--color-accent-hover": f"var(--color-bobine-{STEPS[text + 1]})",
                    "--color-accent-solid": "var(--color-bobine-700)", "--color-accent-solid-hover": "var(--color-bobine-800)",
                    "--color-accent-solid-pressed": "var(--color-bobine-900)"}
    light = {"--gray-hue": str(lh), "--gray-chroma": f"{lc:g}", **palette, **DANGER_LIGHT, **accent_light,
      "--color-bg": ok(92.4, lc*1.2, lh), "--color-surface": ok(96.8, lc*0.75, lh),
      "--color-surface-raised": ok(98.6, lc*0.5, lh), "--color-border": ok(89.6, lc, lh),
      "--color-border-strong": ok(83.4, lc*1.3, lh), "--color-overlay": ok(98.4, lc*0.5, lh),
      "--color-fg": ok(23, lc*1.6, lh), "--color-fg-muted": ok(45, lc*1.8, lh), "--color-fg-subtle": ok(60, lc*1.6, lh),
      "--color-timeline-lane": ok(94, lc*0.9, lh), "--color-scrollbar-thumb": ok(79, lc*1.2, lh),
      "--color-scrollbar-thumb-hover": ok(62, lc*1.3, lh),
      "--color-hover": ok(35, 0.03, lh, 0.055), "--color-field": ok(35, 0.03, lh, 0.045),
      "--color-field-hover": ok(35, 0.03, lh, 0.075), "--color-pressed": ok(35, 0.03, lh, 0.1),
      "--color-scrim": ok(30, 0.03, lh, 0.2)}
    # Contrastes clés (WCAG AA : 4,5 pour le texte, 3 pour les grands textes et les contrôles).
    acc = lambda i: (LS[i]/100, t["chroma"][i], h)
    neutral_dark = lambda L: (L/100, gc, gh)
    checks = {
      "dark fg/bg": contrast(neutral_dark(96.5), neutral_dark(15.5)),
      "dark muted/surface": contrast(neutral_dark(65.5) if False else (0.705, gc, gh), neutral_dark(20.5)),
      "dark accent/surface": contrast(acc(5), neutral_dark(20.5)),
      "dark white/accent-solid": contrast((1, 0, 0), acc(7)),
      "light fg/bg": contrast((0.23, lc*1.6, lh), (0.924, lc*1.2, lh)),
      "light muted/surface": contrast((0.45, lc*1.8, lh), (0.968, lc*0.75, lh)),
      "light accent/surface": contrast(acc(t.get("text_step", 7)), (0.968, lc*0.75, lh)),
      "light accent/bg": contrast(acc(t.get("text_step", 7)), (0.924, lc*1.2, lh)),
      "light white/accent-solid": contrast((1, 0, 0), acc(7)),
    }
    report.append((tid, checks))
    d = os.path.join(OUT, tid)
    os.makedirs(d, exist_ok=True)
    manifest = {"id": tid, "kind": "theme", "name": t["name"], "description": t["description"],
                "author": "Genez", "version": "1.0.0", "api": "1",
                "theme": "theme.json"}
    with open(os.path.join(d, "bobine.json"), "w") as f: json.dump(manifest, f, ensure_ascii=False, indent=2); f.write("\n")
    with open(os.path.join(d, "theme.json"), "w") as f: json.dump({"light": light, "dark": dark}, f, ensure_ascii=False, indent=2); f.write("\n")

for tid, checks in report:
    print(tid)
    for k, v in checks.items():
        print(f"  {k:28s} {v:5.2f}")
