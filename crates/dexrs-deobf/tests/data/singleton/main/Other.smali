.class public final Lsg/Other;
.super Ljava/lang/Object;

# A singleton of another class, built in this class's <clinit>: Impl's initialisation is
# init-pure, so the merge constructs it (StringFog's IMPL shape).

.field private static final IMPL:Lsg/Impl;

.method static constructor <clinit>()V
    .registers 1
    new-instance v0, Lsg/Impl;
    invoke-direct {v0}, Lsg/Impl;-><init>()V
    sput-object v0, Lsg/Other;->IMPL:Lsg/Impl;
    return-void
.end method

.method public static twice(I)I
    .registers 2
    sget-object v0, Lsg/Other;->IMPL:Lsg/Impl;
    invoke-virtual {v0, p0}, Lsg/Impl;->twice(I)I
    move-result v0
    return v0
.end method
