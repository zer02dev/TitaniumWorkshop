// Dane demo do podglądu UI w zwykłej przeglądarce (`npm run dev`),
// gdy nie ma dostępu do rdzenia w Ruście. Odpowiadają examples/vault.
import type { ObjectRef, VaultSummary } from "./api";

const assumption = (id: string, kind: string, title: string, path: string): ObjectRef => ({
  id,
  object_type: "assumption",
  title,
  status: "aktywne",
  kind,
  path,
});

export const demoVault: VaultSummary = {
  id: "01JDA00000000000000000V001",
  root: "examples/vault",
  errors: [],
  projects: [
    {
      slug: "e36",
      title: "BMW E36 328i Turbo",
      status: "w-trakcie",
      assumptions: [
        assumption("A002", "ograniczenie", "Budżet całkowity 40 000 zł", "projects/e36/assumptions/budzet.md"),
        assumption("A001", "cel", "300 KM na kołach", "projects/e36/assumptions/cel-moc.md"),
      ],
      regions: [
        {
          slug: "silnik",
          title: "Silnik",
          assumptions: [
            assumption(
              "A003",
              "decyzja",
              "Turbo zamiast kompresora",
              "projects/e36/regions/silnik/assumptions/turbo-zamiast-kompresora.md",
            ),
          ],
          counts: { plan: 1, task: 2, note: 1, part: 1, spec: 1 },
        },
        {
          slug: "zawieszenie",
          title: "Zawieszenie",
          assumptions: [],
          counts: { task: 1, part: 1 },
        },
      ],
    },
  ],
};
