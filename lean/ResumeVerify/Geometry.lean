import ResumeVerify.Model
namespace ResumeVerify
def inside (outer inner : Box) : Prop :=
  outer.left ≤ inner.left ∧ outer.top ≤ inner.top ∧
  inner.right ≤ outer.right ∧ inner.bottom ≤ outer.bottom ∧
  inner.left ≤ inner.right ∧ inner.top ≤ inner.bottom
instance (o i : Box) : Decidable (inside o i) := inferInstanceAs (Decidable (_ ∧ _ ∧ _ ∧ _ ∧ _ ∧ _))
def glyphBox (r : Run) (g : Glyph) (b : Box) : Box :=
  ⟨r.x+g.x+(b.left*r.size)/1000-2, r.y+g.y+(b.top*r.size)/1000-2,
   r.x+g.x-((-b.right*r.size)/1000)+2, r.y+g.y-((-b.bottom*r.size)/1000)+2⟩
def glyphFits (region : Box) (r : Run) (g : Glyph) : Prop :=
  match g.units with
  | none => True
  | some b => inside region (glyphBox r g b)
instance (b : Box) (r : Run) (g : Glyph) : Decidable (glyphFits b r g) := by unfold glyphFits; split <;> infer_instance

def clusterChain : List Glyph → Prop
  | [] => True
  | [_] => True
  | a::b::rest => ((a.first = b.first ∧ a.last = b.last) ∨ a.last = b.first) ∧ clusterChain (b::rest)
def clusterDecision : (gs : List Glyph) → Decidable (clusterChain gs)
  | [] => isTrue trivial
  | [_] => isTrue trivial
  | a::b::rest =>
    let _ := clusterDecision (b::rest)
    inferInstanceAs (Decidable (((a.first = b.first ∧ a.last = b.last) ∨ a.last = b.first) ∧ clusterChain (b::rest)))
instance (gs : List Glyph) : Decidable (clusterChain gs) := clusterDecision gs

def runValid (region : Box) (r : Run) : Prop :=
  r.face < 3 ∧ 32768 ≤ r.size ∧ r.size ≤ 147456 ∧ 0 ≤ r.advance ∧
  region.left ≤ r.x ∧ r.x+r.advance ≤ region.right ∧
  r.bytes ≠ [] ∧ r.glyphs ≠ [] ∧
  (r.glyphs.head?).map Glyph.first = some 0 ∧
  (r.glyphs.getLast?).map Glyph.last = some r.bytes.length ∧ clusterChain r.glyphs ∧
  (∀ b ∈ r.bytes, b < 256) ∧
  (∀ g ∈ r.glyphs, 0 < g.id ∧ g.first < g.last ∧ g.last ≤ r.bytes.length ∧ glyphFits region r g)
instance (b : Box) (r : Run) : Decidable (runValid b r) := by unfold runValid; infer_instance

def runsValid (region : Box) (rs : List Run) : Prop := ∀ r ∈ rs, runValid region r
instance (b : Box) (rs : List Run) : Decidable (runsValid b rs) := by unfold runsValid; infer_instance

def linkedRuns (rs : List Run) : Prop := ∀ pair ∈ rs.zip rs.tail,
  pair.2.x = pair.1.x+pair.1.advance ∧ pair.2.y = pair.1.y
instance (rs : List Run) : Decidable (linkedRuns rs) := by unfold linkedRuns; infer_instance

def lineValid (region : Box) (l : Line) : Prop :=
  l.runs ≠ [] ∧ (l.runs.head?).map Run.x = some l.origin ∧
  (∀ r ∈ l.runs, r.y = l.baseline) ∧ linkedRuns l.runs ∧ runsValid region l.runs
instance (b : Box) (l : Line) : Decidable (lineValid b l) := by unfold lineValid; infer_instance
def runsTop (rs : List Run) (fallback : Int) : Int := rs.foldl (fun acc r =>
  r.glyphs.foldl (fun acc g => match g.units with | none => acc | some b => min acc (glyphBox r g b).top) acc) fallback
def runsBottom (rs : List Run) (fallback : Int) : Int := rs.foldl (fun acc r =>
  r.glyphs.foldl (fun acc g => match g.units with | none => acc | some b => max acc (glyphBox r g b).bottom) acc) fallback
def linesSeparated (ls : List Line) : Prop := ∀ pair ∈ ls.zip ls.tail,
  runsBottom pair.1.runs pair.1.baseline ≤ runsTop pair.2.runs pair.2.baseline
instance (ls : List Line) : Decidable (linesSeparated ls) := by unfold linesSeparated; infer_instance
end ResumeVerify
