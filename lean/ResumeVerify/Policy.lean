import ResumeVerify.Coverage
namespace ResumeVerify
-- Standard minimum page margin: 0.5 in (36 pt) at 4096 grid units per point.
def minMargin : Int := 147456
def profileValid (p : Profile) : Prop :=
  589824 ≤ p.width ∧ p.width ≤ 5898240 ∧ 589824 ≤ p.height ∧ p.height ≤ 5898240 ∧
  minMargin ≤ p.margin ∧ 2*p.margin < p.width ∧ 2*p.verticalMargin+p.headerHeight < p.height ∧
  40960 ≤ p.bodySize ∧ p.bodySize ≤ 98304 ∧ p.bodySize ≤ p.headingSize ∧ p.headingSize ≤ 147456 ∧
  p.bodySize ≤ p.leading ∧ p.leading ≤ 196608 ∧ p.bodySize ≤ p.headerLeading ∧ p.headerLeading ≤ 196608 ∧
  (∀ n ∈ [p.blockGap,p.sectionGap,p.rowGap,p.headerHeight,p.indent,p.markerWidth,p.markerGap,p.labelGap], 0 ≤ n ∧ n ≤ 589824) ∧
  4096 ≤ p.markerWidth ∧ p.markerWidth ≤ 32768 ∧
  minMargin ≤ p.verticalMargin ∧ p.verticalMargin ≤ 589824 ∧
  (∀ n ∈ p.lineAscent.toList ++ p.lineDescent.toList ++ p.headerRule.toList ++ [p.headerBaseline,p.paragraphGap,p.sectionTail,p.leftInset,p.rightInset,p.ruleOffset,p.ruleThickness,p.headerRuleThickness], 0 ≤ n ∧ n ≤ 589824) ∧
  p.margin+p.leftInset < p.width-p.margin-p.rightInset ∧
  0 < p.maxPages ∧ p.maxPages ≤ 20
instance (p : Profile) : Decidable (profileValid p) := by unfold profileValid; infer_instance

def bodyTop (p : Profile) (hasHeader : Bool) (page : Nat) : Int :=
  p.verticalMargin + if hasHeader && (page == 0 || p.repeatHeader) then p.headerHeight else 0

def blockSize (p : Profile) (b : Block) : Int := if b.spec.kind = 0 then p.headingSize else p.bodySize
def textOrigin (p : Profile) (b : Block) : Int := p.margin +
  (if b.spec.kind = 0 then p.leftInset+2 else p.indent) +
  (if b.spec.kind = 4 then p.markerWidth+p.markerGap else 0)
def bodyOrigin (p : Profile) (b : Block) : Int := textOrigin p b+advance b.labelRuns+
  (if b.labelRuns = [] then 0 else p.labelGap)
def firstBaseline (p : Profile) (b : Block) : Int := b.region.top+(p.lineAscent.getD (blockSize p b))+
  (if b.spec.kind = 0 then p.sectionGap else 0)+(if b.spec.paragraphBefore then p.paragraphGap else 0)

def markerBox (p : Profile) (b : Block) : Box :=
  let x := p.margin+p.indent
  let mid := firstBaseline p b-blockSize p b/3
  ⟨x, mid-p.markerWidth/2, x+p.markerWidth, mid+p.markerWidth/2⟩
def ruleBox (p : Profile) (b : Block) : Box :=
  let y := firstBaseline p b+p.ruleOffset
  ⟨p.margin+p.leftInset,y,p.width-p.margin-p.rightInset,y+p.ruleThickness⟩
def runLeft (r : Run) : Int := r.glyphs.foldl (fun acc g => match g.units with | none => acc | some box => min acc (glyphBox r g box).left) r.x
def runRight (r : Run) : Int := r.glyphs.foldl (fun acc g => match g.units with | none => acc | some box => max acc (glyphBox r g box).right) (r.x+r.advance)

def markerClear (p : Profile) (b : Block) (r : Run) (g : Glyph) : Prop :=
  match g.units with | none => True | some box => (markerBox p b).right ≤ (glyphBox r g box).left
instance (p : Profile) (b : Block) (r : Run) (g : Glyph) : Decidable (markerClear p b r g) := by
  unfold markerClear; split <;> infer_instance

def blockValid (p : Profile) (hasHeader : Bool) (pages : Nat) (b : Block) : Prop :=
  (b.spec.kind = 0 → b.spec.keepNext = true) ∧ (b.spec.kind = 4 → b.spec.maxLines ≤ 2) ∧
  0 ≤ b.spec.spaceAfter ∧ b.spec.spaceAfter ≤ 589824 ∧ linesSeparated b.lines ∧
  b.spec.kind < 5 ∧ b.id = b.spec.id ∧ b.page < pages ∧
  b.region.left = p.margin ∧ b.region.right = p.width-p.margin ∧
  bodyTop p hasHeader b.page ≤ b.region.top ∧ b.region.bottom ≤ p.height-p.verticalMargin ∧
  coverage b ∧ b.spec.minLines ≤ b.lines.length ∧ b.lines.length ≤ b.spec.maxLines ∧
  0 < b.lines.length ∧ b.spec.maxLines ≤ 8 ∧
  (∀ l ∈ b.lines, lineValid b.region l ∧ l.origin = bodyOrigin p b ∧
    (∀ r ∈ l.runs, r.size = (if r.small then 32768 else blockSize p b))) ∧
  (∀ pair ∈ b.lines.zipIdx, pair.1.baseline = firstBaseline p b+(Int.ofNat pair.2)*p.leading) ∧
  runsValid b.region b.labelRuns ∧ linkedRuns b.labelRuns ∧
  (∀ r ∈ b.labelRuns, r.y = firstBaseline p b ∧ r.size = (if r.small then 32768 else blockSize p b)) ∧
  (b.labelRuns ≠ [] → (b.labelRuns.head?).map Run.x = some (textOrigin p b)) ∧
  runsValid b.region b.right ∧ linkedRuns b.right ∧
  (∀ r ∈ b.right, r.y = firstBaseline p b ∧ r.size = (if r.small then 32768 else blockSize p b)) ∧
  (b.spec.kind ≠ 1 → b.right = []) ∧
  (b.spec.kind ≠ 4 → b.labelRuns = []) ∧
  ((b.spec.kind = 0 ∨ b.spec.kind = 1 ∨ b.spec.kind = 2) → b.lines.length = 1) ∧
  (∀ l ∈ b.lines, ∀ a ∈ l.runs, ∀ r ∈ b.right, runRight a+p.rowGap ≤ runLeft r) ∧
  (b.spec.kind = 4 → ∀ r ∈ b.labelRuns ++ b.lines.flatMap Line.runs, ∀ g ∈ r.glyphs,
    markerClear p b r g) ∧
  b.markers = (if b.spec.kind = 4 then [markerBox p b] else []) ∧
  b.rules = (if b.spec.kind = 0 then [ruleBox p b] else []) ∧
  (∀ box ∈ b.markers ++ b.rules, inside b.region box) ∧
  b.region.bottom = firstBaseline p b+(Int.ofNat (b.lines.length-1))*p.leading+
    (p.lineDescent.getD (max (p.leading-blockSize p b) 12288))+p.blockGap+(if b.spec.kind = 0 then p.sectionTail else 0)+b.spec.spaceAfter
instance (p : Profile) (h : Bool) (n : Nat) (b : Block) : Decidable (blockValid p h n b) := by unfold blockValid; infer_instance

def headerRegion (p : Profile) (cell : Nat) : Box :=
  let left := p.margin+p.leftInset
  let right := p.width-p.margin-p.rightInset
  let w := right-left
  let lo := if cell = 0 then left else if cell = 1 then left+w*23/100 else left+w*77/100
  let hi := if cell = 0 then left+w*23/100 else if cell = 1 then left+w*77/100 else right
  ⟨lo,p.verticalMargin,hi,p.verticalMargin+p.headerHeight⟩
def headerRules (p : Profile) (h : HeaderLine) : List Box :=
  if h.cell = 0 ∧ h.line = 0 then match p.headerRule with
    | none => []
    | some y => [⟨p.margin+p.leftInset,y-p.headerRuleThickness/2,p.width-p.margin-p.rightInset,y-p.headerRuleThickness/2+p.headerRuleThickness⟩]
  else []
def headerValid (p : Profile) (pages : Nat) (specs : List HeaderSpec) (h : HeaderLine) : Prop :=
  h.page < pages ∧ (h.page = 0 ∨ p.repeatHeader = true) ∧ h.cell < 3 ∧ h.line < 3 ∧
  specs[h.specIndex]? = some ⟨h.cell,h.line,sources h.runs⟩ ∧
  h.runs ≠ [] ∧ runsValid h.region h.runs ∧ linkedRuns h.runs ∧
  h.region = headerRegion p h.cell ∧ h.rules = headerRules p h ∧
  (∀ box ∈ h.rules, inside ⟨p.margin,p.verticalMargin,p.width-p.margin,p.verticalMargin+p.headerHeight⟩ box) ∧
  (∀ r ∈ h.runs, r.y = p.headerBaseline+(Int.ofNat h.line)*p.headerLeading ∧
    r.size = (if r.small then 32768 else if h.cell = 1 ∧ h.line = 0 then p.headingSize+16384 else p.bodySize)) ∧
  (h.runs.head?).map Run.x = some (if h.cell = 0 then h.region.left+2 else if h.cell = 1 then (h.region.left+h.region.right-advance h.runs)/2 else h.region.right-advance h.runs-2)
instance (p : Profile) (n : Nat) (s : List HeaderSpec) (h : HeaderLine) : Decidable (headerValid p n s h) := by unfold headerValid; infer_instance

def pageGroupStarts (previous : String) : List Block → List String
  | [] => []
  | b :: bs =>
    let rest := pageGroupStarts b.spec.pageGroup bs
    if b.spec.pageGroup = "" ∨ b.spec.pageGroup = previous then rest
    else b.spec.pageGroup :: rest

-- Whole-entry policy is independent of the older adjacent keepNext flags.
-- A named group cannot recur after another source block, and all of its
-- members must be assigned to the same page.
def pageGroupsValid (bs : List Block) : Prop :=
  (pageGroupStarts "" bs).Pairwise (· ≠ ·) ∧
  (∀ a ∈ bs, ∀ b ∈ bs, a.spec.pageGroup ≠ "" →
    a.spec.pageGroup = b.spec.pageGroup → a.page = b.page)
instance (bs : List Block) : Decidable (pageGroupsValid bs) := by
  unfold pageGroupsValid; infer_instance

def sequenceValid (d : Input) : Prop :=
  pageGroupsValid d.blocks ∧
  d.expected ≠ [] ∧ d.blocks.map Block.spec = d.expected ∧
  (d.expected.map Spec.id).Pairwise (· ≠ ·) ∧
  (d.blocks.getLast?).map Block.page = some (d.pages-1) ∧
  (d.blocks.head?).map Block.page = some 0 ∧
  (∀ pair ∈ d.blocks.zip d.blocks.tail,
    pair.1.page ≤ pair.2.page ∧ pair.2.page ≤ pair.1.page+1 ∧
    (pair.1.page = pair.2.page → pair.1.region.bottom ≤ pair.2.region.top) ∧
    (pair.1.spec.keepNext = true → pair.1.page = pair.2.page)) ∧
  (∀ pair ∈ d.header.zip d.header.tail,
    pair.1.page = pair.2.page ∧ pair.1.cell = pair.2.cell →
      runsBottom pair.1.runs d.profile.verticalMargin ≤ runsTop pair.2.runs d.profile.height) ∧
  (d.expected.getLast?).map Spec.keepNext = some false ∧
  (d.header.map (fun h => (h.page,h.specIndex))).Pairwise (· ≠ ·) ∧
  d.header.length = d.headerSpecs.length*(if d.profile.repeatHeader then d.pages else 1) ∧
  (d.headerSpecs.map (fun s => (s.cell,s.line))).Pairwise (· ≠ ·) ∧
  (∀ s ∈ d.headerSpecs, s.cell < 3 ∧ s.line < 3 ∧ s.source ≠ [])
instance (d : Input) : Decidable (sequenceValid d) := by unfold sequenceValid; infer_instance
end ResumeVerify
