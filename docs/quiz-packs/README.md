# Quiz packs

Each `*.json` file in `docs/quiz-packs/` is one quiz pack published to the Quiz Hub
(https://quiz.tuquet.com/hub). Push changes to `main` and the
`Publish: quiz packs` workflow validates every pack and publishes changed ones
to Supabase. Unchanged packs are skipped. A changed pack gets `version + 1`
automatically, so learners see an **Update** button in the Quiz Hub.

## Contribute

1. Add a new `docs/quiz-packs/<slug>.json` or edit an existing pack.
2. Open a pull request — CI runs `validate` only (no publish).
3. After merge to `main`, CI publishes the changed pack.

## Pack format

```json
{
  "id": "java-core",
  "title": "Java Core Essentials",
  "description": "Short summary of what the pack covers.",
  "category": "java",
  "difficulty": "medium",
  "language": "en",
  "published": true,
  "questions": [
    {
      "question": "What does `==` compare for two String variables?",
      "questionType": "single",
      "options": ["Reference identity", "Text content", "Hash codes"],
      "correctIndices": [0],
      "explanation": "Short reason shown after answering.",
      "points": 1
    }
  ]
}
```

## Rules (enforced by validation)

- `id`: lowercase slug (`a-z`, `0-9`, `-`), 2–64 chars, unique across packs, equal to the file name.
- `title` required; `description`, `category`, `difficulty` (`easy`/`medium`/`hard`), `language`, `published` optional (`published` defaults to the current value on update, `false` on create).
- `questionType`: `single`, `multi` or `survey` (default `single`).
- `options`: 2–5 non-empty strings.
- `correctIndices`: numbers between `0` and `options.length - 1`; at least one for `single`/`multi` (use `multi` with several indices for multi-select). `survey` may omit them and accepts any non-empty selection.
- No duplicate question text in the same pack.
- `points` 1–20 (default 1), `durationSeconds` 10–600 (default 45), `mediaContent` up to 64 KB.
- Max 500 questions per pack.

Do not put secrets or private material in packs — they are public.
