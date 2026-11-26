// Rappel du compte sur le logo de lancement : « Bon retour, » puis le prénom, et l'offre, gardés
// par l'UI au lancement précédent (`rememberForSplash`, components/account/account.ts). Script
// classique et synchrone, chargé juste après le splash : il s'affiche avant React, sans réseau.
(() => {
  let saved = null;
  try {
    saved = JSON.parse(localStorage.getItem("bobine.splash.account") || "null");
  } catch {
    return;
  }
  const splash = document.getElementById("splash");
  // La fenêtre détachée de l'agent partage cette page : pas de rappel là-bas.
  const detached = new URLSearchParams(location.search).get("window") === "agent";
  if (!saved || typeof saved.lead !== "string" || !splash || detached) return;

  // Une ligne du titre, montée sous son masque (styles dans index.html).
  const line = (...parts) => {
    const outer = document.createElement("span");
    outer.className = "who-line";
    const inner = document.createElement("span");
    inner.append(...parts);
    outer.append(inner);
    return outer;
  };
  const who = document.createElement("div");
  who.className = "who";
  const name = typeof saved.name === "string" && saved.name ? saved.name : null;
  if (name) {
    const accent = document.createElement("span");
    accent.className = "who-name";
    accent.textContent = name;
    const nameLine = line(accent, ".");
    nameLine.firstChild.style.animationDelay = "360ms";
    who.append(line(`${saved.lead},`), nameLine);
  } else {
    who.append(line(`${saved.lead}.`));
  }
  if (typeof saved.plan === "string" && saved.plan) {
    const plan = document.createElement("span");
    plan.className = "who-plan";
    plan.textContent = saved.plan;
    who.append(plan);
  }
  splash.append(who);
})();
