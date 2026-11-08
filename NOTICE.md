# Font and KaTeX notices

## Inter branding artwork

The ChatWright wordmarks contain outlined glyphs from Inter 4.1, from the
[official Inter project](https://github.com/rsms/inter/tree/v4.1). The unmodified
upright and italic source fonts are retained in `src/assets/fonts/`. Application
text uses the interface and reading fonts described below.

Copyright (c) 2016 The Inter Project Authors.
Redistributed under the SIL Open Font License 1.1; see
[the complete licence](public/third-party/inter/OFL.txt). Vite copies this licence
to `dist/third-party/inter/OFL.txt` for distribution with the compiled application.

Sources:

- [InterVariable.woff2](https://github.com/rsms/inter/blob/v4.1/docs/font-files/InterVariable.woff2)
- [InterVariable-Italic.woff2](https://github.com/rsms/inter/blob/v4.1/docs/font-files/InterVariable-Italic.woff2)

SHA-256:

```text
693b77d4f32ee9b8bfc995589b5fad5e99adf2832738661f5402f9978429a8e3  InterVariable.woff2
e564f652916db6c139570fefb9524a77c4d48f30c92928de9db19b6b5c7a262a  InterVariable-Italic.woff2
```

## ChatWright interface and reading fonts

The application uses **Manrope 4.505** for chrome and **Source Sans 3 3.052**
for conversation prose, including its italic face. All three variable TTFs are
unmodified and served locally. No runtime font service or network request is used.

Source: the [Google Fonts repository](https://github.com/google/fonts/tree/86aced91de05cd4f96a06838124cca45be337b2b),
pinned revision `86aced91de05cd4f96a06838124cca45be337b2b`, directories
`ofl/manrope` and `ofl/sourcesans3`. The italic file comes from the same revision.

- Manrope: Copyright 2018 The Manrope Project Authors. SIL OFL 1.1;
  [complete licence](public/third-party/manrope/OFL.txt).
- Source Sans 3: Copyright 2010–2020 Adobe (bundled licence); © 2023 Adobe (font metadata).
  Reserved Font Name Source. SIL OFL 1.1;
  [complete licence](public/third-party/sourcesans3/OFL.txt).

Vite copies both licences to `dist/third-party/` for distribution.
SHA-256 of bundled files in `src/assets/fonts/`:

```text
3ae11c49db0455a3cc33e37d380f20fdb8c7f8b41dc07625c177e3d87a9d6ae6  Manrope[wght].ttf
042fe2cc0b933e328410d7acbd0aa6a1873dca5aef81875f4bc214b08825c7b9  SourceSans3[wght].ttf
39e3ab05ccd7cb94907c31005bb5bec1d5432f0b096a2b782976e217a540eb6c  SourceSans3-Italic[wght].ttf
```

## KaTeX

ChatWright bundles [KaTeX 0.19.0](https://github.com/KaTeX/KaTeX/tree/v0.19.0)
and its math fonts. Copyright (c) 2013–2020 Khan Academy and other contributors.
The MIT licence is included at
[`public/third-party/katex/LICENSE`](public/third-party/katex/LICENSE) and copied
by Vite to `dist/third-party/katex/LICENSE` for distribution with the application.
