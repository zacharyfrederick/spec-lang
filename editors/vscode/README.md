# spec-lang for VS Code / Cursor / Antigravity

Syntax highlighting and bracket/comment configuration for `.spec` files.

## Local Install

Symlink or copy this directory into your editor's extensions folder and reload the window:

```bash
# VS Code
ln -s "$(pwd)/editors/vscode" ~/.vscode/extensions/spec-lang

# Cursor
ln -s "$(pwd)/editors/vscode" ~/.cursor/extensions/spec-lang
```

## Packaging a `.vsix`

```bash
cd editors/vscode
npx @vscode/vsce package
code --install-extension spec-lang-0.1.0.vsix
```
