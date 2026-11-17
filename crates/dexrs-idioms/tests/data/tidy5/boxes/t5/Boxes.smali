.class public Lt5/Boxes;
.super Ljava/lang/Object;
.source "Boxes.java"

# Two-way phis of references whose values are boxes of two different numeric types. The
# bytecode moves a reference; printed as a bare conditional, `z ? num : obj`, JLS §15.25
# would make the conditional numeric: it would unbox the branch taken (NullPointerException
# for null) and box the result again (another object, of another class). Legalise casts the
# first branch to the conditional's type.

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

# Number r = z ? num : obj;  (Integer and Long)
.method public static mixBox(ZLjava/lang/Integer;Ljava/lang/Long;)Ljava/lang/Number;
    .registers 4
    if-eqz p0, :b
    move-object v0, p1
    goto :j
    :b
    move-object v0, p2
    :j
    return-object v0
.end method

# Object r = z ? num : ch;  (Integer and Character)
.method public static mixChar(ZLjava/lang/Integer;Ljava/lang/Character;)Ljava/lang/Object;
    .registers 4
    if-eqz p0, :b
    move-object v0, p1
    goto :j
    :b
    move-object v0, p2
    :j
    return-object v0
.end method

# Object r = z ? a.get(0) : b.get(0);  (List<Integer> and List<Long>: the typer sees boxes
# through the signature where the descriptor says Object)
.method public static lists(ZLjava/util/List;Ljava/util/List;)Ljava/lang/Object;
    .registers 5
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(Z",
            "Ljava/util/List<",
            "Ljava/lang/Integer;",
            ">;",
            "Ljava/util/List<",
            "Ljava/lang/Long;",
            ">;)",
            "Ljava/lang/Object;"
        }
    .end annotation
    const/4 v1, 0x0
    if-eqz p0, :b
    invoke-interface {p1, v1}, Ljava/util/List;->get(I)Ljava/lang/Object;
    move-result-object v0
    goto :j
    :b
    invoke-interface {p2, v1}, Ljava/util/List;->get(I)Ljava/lang/Object;
    move-result-object v0
    :j
    return-object v0
.end method

# Integer r = z ? a : b;  (the same box type: a reference conditional already, no cast)
.method public static sameBox(ZLjava/lang/Integer;Ljava/lang/Integer;)Ljava/lang/Integer;
    .registers 4
    if-eqz p0, :b
    move-object v0, p1
    goto :j
    :b
    move-object v0, p2
    :j
    return-object v0
.end method

# long r = z ? num.intValue() : obj.longValue();  (a primitive phi: the bytecode unboxes,
# and so may the printed conditional)
.method public static primBox(ZLjava/lang/Integer;Ljava/lang/Long;)J
    .registers 5
    if-eqz p0, :b
    invoke-virtual {p1}, Ljava/lang/Integer;->intValue()I
    move-result v0
    int-to-long v0, v0
    goto :j
    :b
    invoke-virtual {p2}, Ljava/lang/Long;->longValue()J
    move-result-wide v0
    :j
    return-wide v0
.end method
