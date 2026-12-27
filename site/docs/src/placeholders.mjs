// Markdown plugin that fills the site placeholders in page text and code.
export function placeholderPlugin(values) {
    const fill = (node, context) => {
        let value = node.value;
        for (const [placeholder, replacement] of Object.entries(values)) {
            value = value.replaceAll(placeholder, () => replacement);
        }
        if (value !== node.value) {
            context.setField(node, "value", value);
        }
    };
    // Markdown reads a bare `__NAME__` in prose as bold, so the source text
    // tells it apart from bold that the page really asks for.
    const fillBold = (node, context) => {
        const { start, end } = node.position;
        const written = context.source.slice(start.offset, end.offset);
        if (Object.hasOwn(values, written)) {
            return { type: "text", value: values[written] };
        }
        return undefined;
    };
    return {
        // Visitors get node positions only on request.
        options: { position: true },
        strong: fillBold,
        // The values are part of the name so that the content cache, which
        // hashes the config, renders pages again when a value changes.
        name: `purple-placeholders ${JSON.stringify(values)}`,
        text: fill,
        inlineCode: fill,
        code: fill,
    };
}
