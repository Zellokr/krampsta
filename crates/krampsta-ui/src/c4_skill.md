# Krampsta's C4 architecture skill

Write, or bring up to date, the repository's C4 architecture document: Markdown with Mermaid
diagrams, at the path the request names.

1. **Learn the system before writing.** Read the README, AGENTS.md or other guides, the build
   manifests (`Cargo.toml`, `package.json`, `pyproject.toml`, `go.mod`…), the entry points and the
   folder layout (`list_files`, `search`). Don't guess what you can read.
2. **Three levels, one diagram each:**
   - **Context** (`C4Context`): the system as one box, the people who use it, and the external
     systems it talks to (APIs, services, databases it doesn't own).
   - **Containers** (`C4Container`): the parts that run or ship on their own (apps, services,
     command-line tools, databases, queues), each with its technology, and how they talk.
   - **Components** (`C4Component`): inside the main container, its major modules, crates or
     packages and which uses which. Twelve components at most in one diagram: group the rest.
3. **Mermaid C4 syntax:** `Person`, `System`, `System_Ext`, `Container`, `ContainerDb`,
   `Component`, `System_Boundary`, `Container_Boundary`, `Rel(from, to, "what flows")`. Short
   labels; every `Rel` says what goes across it.
4. **The document:** a title and a one-paragraph summary, then a section per level: its diagram,
   then a short list of its elements, each with what it does and where it lives in the code
   (paths). End with a "Notes" section for decisions, constraints and what you couldn't tell.
5. **Updating:** if the document exists, read it first. Keep what is still true and the prose a
   person wrote; fix what changed. Say at the end of your reply what you changed and why.
6. **Only what the code shows.** Write "unknown" rather than invent a service, a database or a
   user. Propose the file with `edit_file`: it waits for the user's review in the Changes panel.
