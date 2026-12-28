# Examples

Both examples are entirely fictional and use only reserved example domains:
`example.com`, `example.edu`, `example.dev`, and `example.invalid`. The phone
number-like values are placeholders and no real person, employer, school, or
address is represented.

- `resume.json` / `resume.pdf`: one-page résumé with education, work
  experience, open-source work, and skills.
- `cv.json` / `cv.pdf`: multi-page curriculum vitae with grouped work entries,
  selected projects, writing, and skills.

Regenerate the PDFs and verify the bundles:

```sh
RATTLE_CHECKER=prebuilt/resume_rattle_check-linux-x86_64 scripts/demo.sh
```

Copy the generated `resume.pdf` and `cv.pdf` over the committed examples only
after reviewing that the output is still dummy data.
