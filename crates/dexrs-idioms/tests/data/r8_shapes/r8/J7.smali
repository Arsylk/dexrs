.class public final Lr8/J7;
.super Ljava/lang/Object;

# A Kotlin object (mobywatel r7.j, SavedStateHandleSupport's helper), R8-renamed: its
# INSTANCE is the static final field `a`.

.field public static final a:Lr8/J7;

.method static constructor <clinit>()V
    .registers 1
    new-instance v0, Lr8/J7;
    invoke-direct {v0}, Lr8/J7;-><init>()V
    sput-object v0, Lr8/J7;->a:Lr8/J7;
    return-void
.end method

.method private constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public final c(Ljava/util/List;)Ljava/lang/Integer;
    .registers 3
    invoke-interface {p1}, Ljava/util/List;->size()I
    move-result v0
    invoke-static {v0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;
    move-result-object v0
    return-object v0
.end method

.method public final d(Ljava/util/List;)Ljava/lang/String;
    .registers 3
    invoke-virtual {p1}, Ljava/lang/Object;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
