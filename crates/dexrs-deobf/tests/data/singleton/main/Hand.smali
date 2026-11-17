.class public final Lsg/Hand;
.super Ljava/lang/Object;

# mix() is called on this from the constructor, but also on another object from use(): it
# is not construction-only, so its write makes t's contents mutable.

.field static final I:Lsg/Hand;
.field final t:[I

.method static constructor <clinit>()V
    .registers 2
    new-instance v0, Lsg/Hand;
    invoke-direct {v0}, Lsg/Hand;-><init>()V
    sput-object v0, Lsg/Hand;->I:Lsg/Hand;
    return-void
.end method

.method constructor <init>()V
    .registers 2
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    const/4 v0, 0x2
    new-array v0, v0, [I
    iput-object v0, p0, Lsg/Hand;->t:[I
    invoke-direct {p0}, Lsg/Hand;->mix()V
    return-void
.end method

.method private mix()V
    .registers 3
    iget-object v0, p0, Lsg/Hand;->t:[I
    const/4 v1, 0x1
    aput v1, v0, v1
    return-void
.end method

.method public static use(Lsg/Hand;)V
    .registers 1
    invoke-direct {p0}, Lsg/Hand;->mix()V
    return-void
.end method
