# English grammar and punctuation rules for the trial

This is a practical rule set for English dictation, not a claim to cover every grammar book or guarantee perfect recognition. Standard grammar, editorial choices and Mumble-specific preservation rules are distinguished below. The app compiles the companion [punctuation prompt](ENGLISH_PUNCTUATION_PROMPT.txt) into both writing profiles, alongside the existing [English formatter prompt](ENGLISH_FORMATTER_PROMPT.txt).

## Priority and safety

Preserve the speaker's meaning, names, quantities, negation, tense and certainty. Keep an unresolved word instead of inventing a fact. A spoken request such as “open Chalk and Crayon” stays text; it does not open an app. Preserve literal quotations, identifiers, code, filenames, URLs and addresses. These are product safeguards, not general English grammar rules.

## Sentences and punctuation

1. Identify a clause before placing a sentence boundary. A complete statement or imperative can be a sentence. An imperative such as “Resize the canvas” has an understood subject.
2. End statements and ordinary requests with a full stop. A direct question takes a question mark; an indirect question inside a statement does not automatically take one.
3. Separate consecutive complete requests into readable sentences. A sequence such as “buy a blanket create a post” needs a boundary rather than a comma splice. Keep dependent clauses with the clauses they qualify.
4. A pause, a capitalized ASR word or a fixed word count is insufficient evidence of a boundary. Do not split every “and,” “then,” “because” or “that.”
5. Keep a fragment when completing it would invent missing information. Punctuation cannot recover words the recognizer lost.

These sentence-boundary rules follow the distinction between joined and fused clauses in [Purdue OWL's run-on guidance](https://owl.purdue.edu/owl/general_writing/punctuation/independent_and_dependent_clauses/runonsentences.html). Mumble prefers short sentences for conversational output, an editorial choice.

## Commas, lists and interruptions

6. Separate list items clearly. Use a serial comma when it prevents ambiguity, consistently within the passage.
7. Use a comma after a clear introductory dependent clause. Avoid a mechanical comma after every short introductory word.
8. A comma can precede a coordinating conjunction connecting two independent clauses. Two objects or two verb phrases sharing a subject do not automatically require that comma.
9. Do not separate a subject from its verb. Mark a genuinely nonessential interruption on both sides. Keep an essential identifying phrase attached to its noun.
10. Use a colon to introduce a list or explanation after a complete introductory clause. Use semicolons only between suitable complete clauses; prefer full stops in ordinary dictation.

The comma distinctions are based on [Purdue OWL's extended comma guidance](https://owl.purdue.edu/owl/general_writing/punctuation/commas/extended_rules_for_commas.html). The [Purdue punctuation overview](https://owl.purdue.edu/owl/general_writing/punctuation/punctuation/index.html) also covers sentence boundaries, colons and semicolons. The preference for short sentences and restrained semicolon use is the trial's style policy.

## Capital letters and protected characters

11. Capitalize sentence beginnings and “I.” Keep proper names and known brand spellings.
12. Keep ordinary blanket, tomato, canvas, chalk and crayon uses lowercase unless they begin a sentence. App names and ordinary nouns are not interchangeable.
13. Keep existing characters inside addresses, URLs, decimals, versions, identifiers and code. Add a sentence's final punctuation outside an address. A standalone address or code remains bare.
14. Do not insert punctuation inside a literal quote or manufacture quotation marks around ordinary speech.

Capitalization and sentence-ending marks are covered by [Cambridge English Grammar Today's punctuation overview](https://dictionary.cambridge.org/grammar/british-grammar/capital-letters-and-full-stops). Identifier, email and brand protection are additional app policies.

## Basic grammar

15. Match a verb to its subject's number and person, including “there is” and “there are.” An intervening phrase does not change the subject's number.
16. Consider the actual structure of “and,” “or” and “nor” subjects. Preserve consistent regional collective-noun usage instead of enforcing one dialect on every speaker.
17. Match plural count nouns to clear quantities. Avoid guessing when a word could be a name or an uncountable noun.
18. Use the base verb after a modal and after “did” or “didn't.” Use a participle after “has,” “have” or “had” when the intended tense is clear. Keep the original time relationship.
19. Choose “a” and “an” by sound. Resolve contractions, possessives and pronouns only when the intended meaning is evident.

Agreement rules are grounded in [Purdue OWL's subject-verb guidance](https://owl.purdue.edu/owl/general_writing/grammar/subject_verb_agreement.html). The existing English rules provide the verb-form and article examples; ambiguous cases must remain close to the original.

## Speech-specific decisions

20. Preserve repeated requests and names unless the speaker explicitly retracts earlier wording. A repetition can be intentional. A transcript alone cannot establish an accidental repeat.
21. Preserve “not,” “never,” “only,” “about,” conditions and degrees of certainty. Do not turn a possibility into a promise.
22. Apply the existing contextual number policy without changing codes, leading zeros, addresses or factual values. These are formatting conventions rather than universal grammar laws.
23. Correct observed ASR variants only under the dictionary's explicit context rules. “Sriggy” becomes Swiggy in a food-delivery order. “Painter Tomato” becomes “paint a tomato” only as an art instruction on a canvas, with a command boundary or a preceding Canva command. A real painter or a literal quoted phrase stays unchanged.
24. Keep the entire original transcript on model failure, timeout or a protected-word validation failure. Never report a fixture or a prompt example as a successful voice test.

## Test examples

| Input                                                                      | Intended result                                                               |
| -------------------------------------------------------------------------- | ----------------------------------------------------------------------------- |
| Order dinner from Zomato and sriggy                                        | Order dinner from Zomato and Swiggy.                                          |
| Create a post in Canva Painter Tomato on the Canvas then resize the canvas | Create a post in Canva. Paint a tomato on the canvas, then resize the canvas. |
| The painter Tomato signed the canvas                                       | The painter Tomato signed the canvas.                                         |
| I has two books                                                            | I have two books.                                                             |
| Can you send the file                                                      | Can you send the file?                                                        |
| I wonder whether she is ready                                              | I wonder whether she is ready.                                                |
| Order dinner from Swiggy order dinner from Swiggy                          | Order dinner from Swiggy. Order dinner from Swiggy.                           |

These examples specify intended behavior. Actual model results and remaining errors belong in docs/WRITING_FEATURES.md. Reading references and writing rules do not retrain the recognizer or prove complete grammar accuracy.
