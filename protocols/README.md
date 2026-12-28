# Protocol files

A protocol teaches Term Pro's Parser to read one kind of message. It is a small
JSON file ending in `.tpprotocol`. It holds data only and can't run anything.

- **Add one:** Protocols tab > Import file. Importing a file with the same `id` replaces the old version.
- **Where they live:** `TermPro.protocols` next to the exe. Files copied there by hand load at the next start.
- **Included with the app:** Dims & Weight, Dims Only, Volume MID and FedEx ADC 3.3.1 (the files in this folder).

Before a file is accepted, Term Pro checks it and parses its own `samples`. If a
sample doesn't give the expected values, the import is refused and says why.

## Example

This made-up weighing scale sends `WT 12.5 kg` or `WT 1.0 lb`, ending in CR LF:

```json
{
  "format": 1,
  "id": "example-scale",
  "name": "Example scale",
  "version": "1.0.0",
  "author": "Your name",
  "description": "Weight-only strings from an example scale.",
  "title": "Weight data",
  "parse": {
    "type": "pattern",
    "pattern": "^WT\\s*(?P<weight>[0-9.]+)\\s*(?P<unit>kg|lb)$"
  },
  "fields": [
    { "id": "weight", "label": "Weight (g)", "numeric": true,
      "unit": { "group": "unit", "factors": { "kg": 1000, "lb": 453.59237 } } }
  ],
  "generate": { "template": "WT {weight:0.1} kg", "ending": "crlf" },
  "samples": [
    { "message": "WT 12.5 kg", "expect": { "weight": "12500" } },
    { "message": "WT 1.0 lb", "expect": { "weight": "454" } }
  ]
}
```

## What each part does

| Key | Meaning |
| --- | --- |
| `format` | Always `1` |
| `id` | Unique name: lower-case letters, digits and dashes |
| `name`, `version`, `author`, `description`, `title` | Text shown in the app |
| `parse` | How to read a message, see below |
| `fields` | The columns, in order. `numeric` fields are right-aligned, and highlighted when empty or zero |
| `read` | Optional. `{ "field": "code", "no_read": ["NOREAD"] }` marks each message GOOD READ or NO READ and turns on the read rate. A message is a no-read when the field is empty or starts with one of the texts |
| `generate` | Optional. How Diagnostics makes test messages |
| `samples` | At least one real message with the values it should give. Add `"good": false` for a no-read |

**`parse` types**

- `pattern`: a regular expression. Each field needs a named group with the same name as its `id`.
- `fixed`: characters at fixed positions. Each field has a `start` (counted from 0) and a `length`.
  With `"find": "[0-9]{4}AB"`, positions are counted from the first match instead of the start of the message.
  Messages too short to hold every field are ignored, unless `min_length` says otherwise.
- `builtin`: a parser that is part of the app. `"engine": "fedex-se"` is the only one.

Messages arrive with their framing already removed: STX ... ETX, or a line ending in LF.

**Converting numbers.** `"scale": 10` multiplies the value. `unit` picks the factor from the message:
for `pattern` give the `group` that holds the unit, for `fixed` give its `start` and `length`.
`decimals` sets how many decimals to keep (none by default). A value that isn't a number, or has an unknown unit, is left empty.

**`generate`.** `template` can use `{length}`, `{width}`, `{height}` and `{weight}` (cm and kg), `{barcode}`,
`{n}` for the message number and `{time}`. `{length:06.1}` means six characters wide, padded with zeros, one decimal.
`ending` is `none`, `cr`, `lf`, `crlf`, `stxetx` or `crlf_wrap`. `no_read` is the text sent in place of a barcode for a no-read.
