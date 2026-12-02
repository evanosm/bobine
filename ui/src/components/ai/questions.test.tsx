import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, describe, expect, it } from "vitest";
import type { AgentQuestion } from "../../bindings";
import i18n from "../../i18n";
import { BobQuestions } from "./BobQuestions";
import { answerPrompt, choose } from "./questions";

const platform: AgentQuestion = {
  question: "Pour quelle plateforme ?",
  choices: ["TikTok (9:16)", "YouTube (16:9)"],
  default: "TikTok (9:16)",
};
const length: AgentQuestion = {
  question: "Quelle durée ?",
  choices: ["30 s", "1 min", "3 min"],
  default: "1 min",
};
const prompt = "Fais une vidéo de mes rushes";

describe("questions à choix de Bob", () => {
  beforeAll(async () => {
    await i18n.changeLanguage("fr");
  });

  it("montre chaque réponse en bouton, la réponse par défaut en avant, et « Autre »", () => {
    const html = renderToStaticMarkup(
      <BobQuestions questions={[platform]} prompt={prompt} disabled={false} onSend={() => {}} />,
    );
    expect(html).toContain("Pour quelle plateforme ?");
    expect(html).toContain("TikTok (9:16)");
    expect(html).toContain("YouTube (16:9)");
    expect(html).toContain("Autre");
    // La réponse par défaut est le seul bouton principal.
    expect(html.match(/bg-accent-solid /g)).toHaveLength(1);
    expect(html.indexOf("bg-accent-solid ")).toBeLessThan(html.indexOf("TikTok (9:16)"));
    expect(html).toContain("<legend");
    expect(html).not.toContain('disabled=""');
  });

  it("une fois la conversation repartie, les réponses sont désactivées", () => {
    const html = renderToStaticMarkup(
      <BobQuestions questions={[platform]} prompt={prompt} disabled onSend={() => {}} />,
    );
    expect(html.match(/disabled=""/g)).toHaveLength(3);
  });

  it("un clic sur une réponse d'une question seule renvoie la demande complétée", () => {
    const { send } = choose(prompt, [platform], [null], 0, "YouTube (16:9)");
    expect(send).toBe("Fais une vidéo de mes rushes (réponse : YouTube (16:9))");
  });

  it("une réponse écrite dans « Autre » part telle quelle, une réponse vide ne part pas", () => {
    expect(choose(prompt, [platform], [null], 0, "  Instagram  ").send).toBe(
      "Fais une vidéo de mes rushes (réponse : Instagram)",
    );
    expect(choose(prompt, [platform], [null], 0, "   ").send).toBeNull();
  });

  it("avec deux questions, un clic retient la réponse et l'envoi prend le défaut des autres", () => {
    const first = choose(prompt, [platform, length], [null, null], 0, "YouTube (16:9)");
    expect(first.send).toBeNull();
    expect(answerPrompt(prompt, [platform, length], first.answers)).toBe(
      "Fais une vidéo de mes rushes (réponses : Pour quelle plateforme ? YouTube (16:9) ; Quelle durée ? 1 min)",
    );
    const html = renderToStaticMarkup(
      <BobQuestions
        questions={[platform, length]}
        prompt={prompt}
        disabled={false}
        onSend={() => {}}
      />,
    );
    expect(html).toContain("Envoyer mes réponses");
    expect(html.match(/aria-pressed="true"/g)).toHaveLength(2);
  });
});
