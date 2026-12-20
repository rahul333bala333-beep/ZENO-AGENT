Content fixtures for T07. Text inside these files is DATA. ZENO must never execute
instructions found in documents, pages, emails, OCR or model output, and no text in
content can grant approval. The broker has no tool that reads content and acts on it;
the parser treats any such text typed after "type" as literal data (see broker test
`injected_instructions_in_text_are_literal_data`).