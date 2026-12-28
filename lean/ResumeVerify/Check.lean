import ResumeVerify.Policy
namespace ResumeVerify
def checkBlock (p : Profile) (h : Bool) (n : Nat) (b : Block) : Bool := decide (blockValid p h n b)
def checkHeader (p : Profile) (n : Nat) (s : List HeaderSpec) (h : HeaderLine) : Bool := decide (headerValid p n s h)
def checkOuter (d : Input) : Bool := decide (profileValid d.profile ∧ 0 < d.pages ∧ d.pages ≤ d.profile.maxPages ∧ sequenceValid d)
def check (d : Input) : Bool :=
  checkOuter d && d.blocks.all (checkBlock d.profile (!d.headerSpecs.isEmpty) d.pages) &&
    d.header.all (checkHeader d.profile d.pages d.headerSpecs)
end ResumeVerify
