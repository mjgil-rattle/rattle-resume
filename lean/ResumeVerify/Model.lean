import Std
namespace ResumeVerify
abbrev Source := List (Nat × Nat × Bool × Bool) -- UTF-8 byte, face index, annotation-size and small-cap flags
structure Box where
  left : Int
  top : Int
  right : Int
  bottom : Int
  deriving DecidableEq, Repr
structure Glyph where
  id : Nat
  first : Nat
  last : Nat
  x : Int
  y : Int
  units : Option Box -- trusted font-outline bounds in the pinned 1000-UPEM face
  deriving DecidableEq, Repr
structure Run where
  x : Int
  y : Int
  face : Nat
  size : Int
  advance : Int
  bytes : List Nat
  glyphs : List Glyph
  small : Bool
  smallCaps : Bool
  deriving DecidableEq, Repr
structure Line where
  first : Nat
  last : Nat
  origin : Int
  baseline : Int
  runs : List Run
  deriving DecidableEq, Repr
structure Spec where
  id : String
  kind : Nat -- section=0, row=1, compact=2, paragraph=3, bullet=4
  body : Source
  label : Source
  right : Source
  required : List Nat
  minLines : Nat
  maxLines : Nat
  keepNext : Bool
  paragraphBefore : Bool
  spaceAfter : Int
  pageGroup : String := ""
  deriving DecidableEq, Repr
structure Block where
  spec : Spec
  id : String
  page : Nat
  region : Box
  lines : List Line
  labelRuns : List Run
  right : List Run
  markers : List Box
  rules : List Box
  deriving DecidableEq, Repr
structure Profile where
  width : Int := 2506752
  height : Int := 3244032
  margin : Int := 147456
  bodySize : Int := 40960
  headingSize : Int := 49152
  leading : Int := 49152
  blockGap : Int := 0
  sectionGap : Int := 24576
  rowGap : Int := 32768
  headerHeight : Int := 196608
  headerLeading : Int := 57344
  repeatHeader : Bool := true
  indent : Int := 32768
  markerWidth : Int := 16384
  markerGap : Int := 20480
  labelGap : Int := 0
  maxPages : Nat := 1
  verticalMargin : Int := 147456
  lineAscent : Option Int := none
  lineDescent : Option Int := none
  headerBaseline : Int := 212992
  paragraphGap : Int := 0
  sectionTail : Int := 20480
  leftInset : Int := 0
  rightInset : Int := 0
  ruleOffset : Int := 12288
  ruleThickness : Int := 2048
  headerRule : Option Int := none
  headerRuleThickness : Int := 2048
  deriving DecidableEq, Repr
structure HeaderSpec where
  cell : Nat
  line : Nat
  source : Source
  deriving DecidableEq, Repr
structure HeaderLine where
  specIndex : Nat
  page : Nat
  cell : Nat
  line : Nat
  region : Box
  runs : List Run
  rules : List Box
  deriving DecidableEq, Repr
structure Input where
  profile : Profile
  pages : Nat
  expected : List Spec
  blocks : List Block
  headerSpecs : List HeaderSpec
  header : List HeaderLine
  deriving DecidableEq, Repr
def emptyInput : Input := ⟨{}, 0, [], [], [], []⟩
def source (r : Run) : Source := r.bytes.map (fun b => (b,r.face,r.small,r.smallCaps))
def sources (rs : List Run) : Source := rs.flatMap source
def advance (rs : List Run) : Int := (rs.map Run.advance).sum
end ResumeVerify
