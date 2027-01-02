# Which questions got an answer?

The published list counts a difference whenever an answer is missing or wrong. To separate the two, use the list and the answer files from **the same run**.

```sh
bun truth-pack/server-numbers/whole-list.ts /var/tmp/server-list
bun tools/server-gaps.ts /var/tmp/server-list/marks.tsv
```

The second command only reads files. It finds the answering program's output for this checkout using the same `NUMBERS_CACHE` setting. For an archived run, pass the folder of uncompressed `.asked` and `.ours` files as the second argument. Keep the full set together. A changed answer can belong to the same entry in two runs, so a successful join alone cannot establish that their sources match.

Each section counts a listed entry once. A placement question can name several entries. A literal `?` from the answering program means it returned no answer. Check whether the product implements the operation and whether the answerer calls it. An entry with both values and missing answers may also have incorrect values. The list alone decides whether an entry passes.

The first two sections group the same differences by question family and by operation. The next section groups entries with no decisive question by the inputs a comparer would need. Its last subset was asked but never produced an observable outcome. Look for inputs that change the result before adding more identical questions.
