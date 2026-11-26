/**
 * Polices OFL embarquées (`crates/graphics/fonts`), chargées à la demande dans l'UI pour que les
 * aperçus de polices aient le rendu de l'export. Une police non embarquée (système,
 * importée) n'est pas chargée : l'aperçu prend alors la police système la plus proche.
 */

// Chargement paresseux : chaque fichier n'est téléchargé que pour un aperçu qui l'utilise.
const files = import.meta.glob<string>("../../../../crates/graphics/fonts/*/*.ttf", {
  query: "?url",
  import: "default",
});

const loaded = new Map<string, Promise<void>>();

/** « Bebas Neue » et le dossier « bebas-neue » se comparent ainsi. */
const key = (text: string) => text.toLowerCase().replace(/[^a-z0-9]/g, "");

/** Graisse d'un fichier statique d'après son nom (`Poppins-SemiBold.ttf` → 600). */
function weightOf(fileName: string): string {
  if (fileName.includes("[")) return "100 900"; // police variable
  const weights: [string, number][] = [
    ["extrabold", 800],
    ["semibold", 600],
    ["black", 900],
    ["bold", 700],
    ["medium", 500],
  ];
  const name = fileName.toLowerCase();
  return String(weights.find(([w]) => name.includes(w))?.[1] ?? 400);
}

/** Charge la police `family` si elle est embarquée (une seule fois). */
export function loadEmbeddedFont(family: string): Promise<void> {
  const existing = loaded.get(family);
  if (existing) return existing;
  const wanted = key(family);
  const sources = Object.entries(files).filter(([path]) => {
    const folder = path.split("/").at(-2) ?? "";
    return key(folder) === wanted;
  });
  const promise = Promise.all(
    sources.map(async ([path, url]) => {
      try {
        const face = new FontFace(family, `url(${await url()})`, {
          weight: weightOf(path.split("/").at(-1) ?? ""),
        });
        document.fonts.add(await face.load());
      } catch {
        // police illisible : l'aperçu garde la police de repli
      }
    }),
  ).then(() => undefined);
  loaded.set(family, promise);
  return promise;
}
