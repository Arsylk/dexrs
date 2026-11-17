.class public final Lsg/Leak;
.super Ljava/lang/Object;

# The same shape as Box, but poke() writes t of an object already built, setN() stores n
# outside a constructor, and hand() returns t: neither t nor n is readable; k is.

.field static final I:Lsg/Leak;
.field final t:[I
.field final k:Ljava/lang/String;
.field n:I

.method static constructor <clinit>()V
    .registers 4
    const/4 v0, 0x2
    new-array v0, v0, [I
    new-instance v1, Lsg/Leak;
    const-string v2, "leak"
    const/4 v3, 0x4
    invoke-direct {v1, v0, v2, v3}, Lsg/Leak;-><init>([ILjava/lang/String;I)V
    sput-object v1, Lsg/Leak;->I:Lsg/Leak;
    return-void
.end method

.method constructor <init>([ILjava/lang/String;I)V
    .registers 4
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    iput-object p1, p0, Lsg/Leak;->t:[I
    iput-object p2, p0, Lsg/Leak;->k:Ljava/lang/String;
    iput p3, p0, Lsg/Leak;->n:I
    return-void
.end method

.method public poke()V
    .registers 3
    iget-object v0, p0, Lsg/Leak;->t:[I
    const/4 v1, 0x0
    aput v1, v0, v1
    return-void
.end method

.method public setN(I)V
    .registers 2
    iput p1, p0, Lsg/Leak;->n:I
    return-void
.end method

.method public static f(I)I
    .registers 2
    sget-object v0, Lsg/Leak;->I:Lsg/Leak;
    iget-object v0, v0, Lsg/Leak;->t:[I
    aget v0, v0, p0
    return v0
.end method

.method public static key()Ljava/lang/String;
    .registers 1
    sget-object v0, Lsg/Leak;->I:Lsg/Leak;
    iget-object v0, v0, Lsg/Leak;->k:Ljava/lang/String;
    return-object v0
.end method
