.class public final Lfx/r8test/PlainHolder;
.super Ljava/lang/Object;

# No metadata: publicized obfuscated backing field `a` with kept public final default getter `getCount`.
.field public final a:I
# Another publicized field `b` whose getter `getAdjusted` has a custom body (must be refused).
.field public final b:I

.method public constructor <init>(II)V
    .registers 3
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    iput p1, p0, Lfx/r8test/PlainHolder;->a:I
    iput p2, p0, Lfx/r8test/PlainHolder;->b:I
    return-void
.end method

.method public final getCount()I
    .registers 2
    iget v0, p0, Lfx/r8test/PlainHolder;->a:I
    return v0
.end method

.method public final getAdjusted()I
    .registers 2
    iget v0, p0, Lfx/r8test/PlainHolder;->b:I
    add-int/lit8 v0, v0, 0x1
    return v0
.end method
