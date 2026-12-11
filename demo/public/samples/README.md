# Sample Markdown

UniView shows text files with line numbers, search (**Ctrl + F**) and line wrapping.

## Features

- Opens files of any size: only the lines on screen are drawn.
- Detects UTF-8, UTF-16 and Windows-1252 text.
- Pretty-prints JSON, with a switch back to the raw file.

```ts
import { UniView } from 'univiewer';
import 'univiewer/style.css';

<UniView file={file} theme="auto" />
```
