# Work of others in RCode

**Fonts.** Inter (The Inter Project Authors) and Geist Mono (The Geist Project Authors), both under the SIL Open Font License 1.1. The texts are in [`ui/fonts`](ui/fonts), and in `LICENSES.txt` of every release.

**Drawings of the service marks** in `ui/js/services.js` come from [lobe-icons](https://github.com/lobehub/lobe-icons), under this licence:

> MIT License
>
> Copyright (c) 2023 LobeHub
>
> Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:
>
> The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.
>
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.

The marks and names belong to their owners. They only show which service you connect to; RCode has no connection to these companies.

**Rust libraries.** `LICENSES.txt` in every release has the licences of all libraries in the program. To make it yourself:

```sh
cargo install cargo-about --locked --features cli
cargo about generate about.hbs -o LICENSES.txt
```
