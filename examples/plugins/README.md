# Plugin examples

For a new standalone plugin project, use one of the three Hello World GitHub
Template repositories (each also publishes an installable `.wormation-plugin`
release showcasing editor fields, dynamic ports, host logging, and an optional
Postman Echo call with a dummy HTTP credential):

- [Rust: wormation/plugin-hello-rust](https://github.com/wormation/plugin-hello-rust)
- [JavaScript: wormation/plugin-hello-javascript](https://github.com/wormation/plugin-hello-javascript)
- [Python: wormation/plugin-hello-python](https://github.com/wormation/plugin-hello-python)

See [Wormation Agent Skills](https://github.com/wormation/agent-skills) for
coding agent support. Click **Use this template** on GitHub or clone a template
directly:

```sh
git clone --depth 1 https://github.com/wormation/plugin-hello-rust.git my-plugin
rm -rf my-plugin/.git && cd my-plugin
sh build.sh
python3 check.py
```

| Local source | Why it remains here |
|---|---|
| [hello](hello/) | Cargo workspace example with dynamic ports and optional host failure fixtures. `just plugin-example` builds it. |
| [javascript](javascript/) and [python](python/) | Offline `just plugin-new` inputs. These use local example identifiers and the checkout's WIT. |
| [format-greeting](format-greeting/) | [Runtime controls, compatibility evidence and reproduction steps](format-greeting/README.md). |
| [code](code/) | Operator-built Code node interpreter, not a template. |

When updating template versions run `python3 examples/plugins/check-starters.py ..`
from the Wormation root (pointing to the parent directory containing sibling
`plugin-hello-rust`, `plugin-hello-javascript`, and `plugin-hello-python`
checkouts). This checks WIT, SDK, manifest, and fixture parity without fetching
or executing remote code.
