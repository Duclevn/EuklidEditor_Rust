// Which colour and which fold level the original gives each byte of a file: its own Lexilla lexers, word lists, properties
// and tables of colours, without a window. Built by colours.py from the source of 1.1.1; nothing of it is part of the app.
//   colours LIST OUT    LIST: lines "language<TAB>path"; OUT: for each, the length (8 bytes), a letter per byte ('A' + class,
//                       in the order of euklid_syntax::Class), the number of lines (8 bytes) and a fold level for each (4 bytes)
#include <algorithm>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <fstream>
#include <initializer_list>
#include <iostream>
#include <iterator>
#include <string>
#include <utility>
#include <vector>

#include "ILexer.h"
#include "Lexilla.h"
#include "SciLexer.h"
#include "Scintilla.h"
#include "editor/LanguageSpecs.h"

struct QString : std::string {
    using std::string::string;
    QString(const std::string& s) : std::string(s) {}
    static QString fromLatin1(const char* s) { return QString(s); }
};
using QLatin1String = std::string;
#include "tables.inc" // cut out of editor/LanguageManager.cpp by colours.py

namespace {
class Document final : public Scintilla::IDocument {
public:
    explicit Document(std::string t) : text(std::move(t)), styles(text.size(), 0) {
        starts.push_back(0);
        for (size_t i = 0; i < text.size(); ++i)
            if (text[i] == '\n' || (text[i] == '\r' && (i + 1 == text.size() || text[i + 1] != '\n'))) starts.push_back(static_cast<Sci_Position>(i + 1));
        levels.assign(starts.size() + 1, SC_FOLDLEVELBASE);
        states.assign(starts.size() + 1, 0);
    }
    int SCI_METHOD Version() const override { return Scintilla::dvRelease4; }
    void SCI_METHOD SetErrorStatus(int) override {}
    Sci_Position SCI_METHOD Length() const override { return static_cast<Sci_Position>(text.size()); }
    void SCI_METHOD GetCharRange(char* b, Sci_Position p, Sci_Position n) const override { std::memcpy(b, text.data() + p, static_cast<size_t>(n)); }
    char SCI_METHOD StyleAt(Sci_Position p) const override { return p < 0 || p >= Length() ? 0 : styles[static_cast<size_t>(p)]; }
    Sci_Position SCI_METHOD LineFromPosition(Sci_Position p) const override {
        return std::upper_bound(starts.begin(), starts.end(), p) - starts.begin() - 1;
    }
    Sci_Position SCI_METHOD LineStart(Sci_Position l) const override {
        return l < 0 ? 0 : l >= static_cast<Sci_Position>(starts.size()) ? Length() : starts[static_cast<size_t>(l)];
    }
    int SCI_METHOD GetLevel(Sci_Position l) const override { return l < 0 || l >= static_cast<Sci_Position>(levels.size()) ? SC_FOLDLEVELBASE : levels[static_cast<size_t>(l)]; }
    int SCI_METHOD SetLevel(Sci_Position l, int v) override {
        if (l < 0 || l >= static_cast<Sci_Position>(levels.size())) return SC_FOLDLEVELBASE;
        return std::exchange(levels[static_cast<size_t>(l)], v);
    }
    int SCI_METHOD GetLineState(Sci_Position l) const override { return l < 0 || l >= static_cast<Sci_Position>(states.size()) ? 0 : states[static_cast<size_t>(l)]; }
    int SCI_METHOD SetLineState(Sci_Position l, int v) override {
        if (l < 0 || l >= static_cast<Sci_Position>(states.size())) return 0;
        return std::exchange(states[static_cast<size_t>(l)], v);
    }
    void SCI_METHOD StartStyling(Sci_Position p) override { at = p; }
    bool SCI_METHOD SetStyleFor(Sci_Position n, char s) override {
        for (; n > 0 && at < Length(); --n) styles[static_cast<size_t>(at++)] = s;
        return true;
    }
    bool SCI_METHOD SetStyles(Sci_Position n, const char* s) override {
        for (; n > 0 && at < Length(); --n) styles[static_cast<size_t>(at++)] = *s++;
        return true;
    }
    void SCI_METHOD DecorationSetCurrentIndicator(int) override {}
    void SCI_METHOD DecorationFillRange(Sci_Position, int, Sci_Position) override {}
    void SCI_METHOD ChangeLexerState(Sci_Position, Sci_Position) override {}
    int SCI_METHOD CodePage() const override { return SC_CP_UTF8; }
    bool SCI_METHOD IsDBCSLeadByte(char) const override { return false; }
    const char* SCI_METHOD BufferPointer() override { return text.c_str(); }
    int SCI_METHOD GetLineIndentation(Sci_Position l) override {
        int n = 0;
        for (Sci_Position p = LineStart(l); p < Length(); ++p) {
            if (text[static_cast<size_t>(p)] == ' ') ++n;
            else if (text[static_cast<size_t>(p)] == '\t') n = (n / 4 + 1) * 4;
            else break;
        }
        return n;
    }
    Sci_Position SCI_METHOD LineEnd(Sci_Position l) const override {
        if (l >= static_cast<Sci_Position>(starts.size()) - 1) return Length();
        Sci_Position p = LineStart(l + 1) - 1;
        if (p > LineStart(l) && text[static_cast<size_t>(p)] == '\n' && text[static_cast<size_t>(p - 1)] == '\r') --p;
        return p;
    }
    static bool trail(char c) { return (static_cast<unsigned char>(c) & 0xC0) == 0x80; }
    Sci_Position SCI_METHOD GetRelativePosition(Sci_Position p, Sci_Position n) const override {
        for (; n > 0; --n) {
            if (p >= Length()) return -1;
            ++p;
            while (p < Length() && trail(text[static_cast<size_t>(p)])) ++p;
        }
        for (; n < 0; ++n) {
            if (p <= 0) return -1;
            --p;
            while (p > 0 && trail(text[static_cast<size_t>(p)])) --p;
        }
        return p;
    }
    int SCI_METHOD GetCharacterAndWidth(Sci_Position p, Sci_Position* width) const override {
        const auto byte = [&](Sci_Position q) { return q < Length() ? static_cast<unsigned char>(text[static_cast<size_t>(q)]) : 0U; };
        if (p < 0 || p >= Length()) {
            if (width) *width = 1;
            return p < 0 ? 0 : 0;
        }
        const unsigned c = byte(p);
        const int n = c < 0x80 ? 1 : c >= 0xF0 ? 4 : c >= 0xE0 ? 3 : c >= 0xC2 ? 2 : 1;
        unsigned v = n == 1 ? c : c & (0x7FU >> n);
        for (int i = 1; i < n; ++i) v = v << 6 | (byte(p + i) & 0x3F);
        if (width) *width = n;
        return static_cast<int>(v);
    }
    std::string text;
    std::vector<char> styles;
    std::vector<Sci_Position> starts;
    std::vector<int> levels, states;
    Sci_Position at = 0;
};

const char* const classes[] = {"", "heading", "keyword", "string", "comment", "number", "link", "type", "function", "variable",
    "operator", "property", "constant", "boolean", "tag", "attribute", "meta", "addition", "deletion", "warning", "error"};
}  // namespace

int main(int argc, char** argv) {
    if (argc != 3) return 2;
    std::ifstream list(argv[1]);
    std::ofstream out(argv[2], std::ios::binary);
    int count = 0;
    const LanguageSpecs::Spec* const* specs = LanguageSpecs::all(&count);
    for (std::string line; std::getline(list, line);) {
        const size_t tab = line.find('\t');
        const std::string id = line.substr(0, tab);
        std::ifstream in(line.substr(tab + 1), std::ios::binary);
        Document doc(std::string(std::istreambuf_iterator<char>(in), {}));
        const LanguageSpecs::Spec* spec = nullptr;
        for (int i = 0; i < count; ++i)
            if (id == specs[i]->id) spec = specs[i];
        if (!spec) return 3;
        Scintilla::ILexer5* lexer = CreateLexer(spec->lexer);
        for (int set = 0; set < spec->keywordCount; ++set)
            if (spec->keywords[set]) lexer->WordListSet(set, spec->keywords[set]);
        lexer->PropertySet("fold", "1");
        // 1.1.1 leaves HTML and XML without folds; with this the regions its lexer would give are written.
        if (getenv("HTML_FOLDS")) lexer->PropertySet("fold.html", "1");
        std::string p = spec->properties;
        for (size_t a = 0; a < p.size();) {
            const size_t b = std::min(p.find('\n', a), p.size());
            const std::string one = p.substr(a, b - a);
            if (const size_t e = one.find('='); e != std::string::npos && e) lexer->PropertySet(one.substr(0, e).c_str(), one.substr(e + 1).c_str());
            a = b + 1;
        }
        lexer->Lex(0, doc.Length(), 0, &doc);
        lexer->Fold(0, doc.Length(), 0, &doc);
        lexer->Release();
        char letter[256];
        std::fill(std::begin(letter), std::end(letter), 'A');
        for (const auto& [style, token] : styleTokens(*spec))
            for (int c = 1; c < 21; ++c)
                if (token == std::string("syntax.") + classes[c]) letter[style & 255] = static_cast<char>('A' + c);
        const int64_t length = static_cast<int64_t>(doc.text.size()), lines = static_cast<int64_t>(doc.starts.size());
        for (char& s : doc.styles) s = letter[static_cast<unsigned char>(s)];
        out.write(reinterpret_cast<const char*>(&length), 8).write(doc.styles.data(), length).write(reinterpret_cast<const char*>(&lines), 8);
        static_assert(sizeof(int) == 4);
        out.write(reinterpret_cast<const char*>(doc.levels.data()), lines * 4);
    }
}
