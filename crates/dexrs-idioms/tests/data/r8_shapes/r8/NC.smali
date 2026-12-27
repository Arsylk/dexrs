.class public final Lr8/NC;
.super Ljava/lang/Object;

# The code the enums r8/N7 and r8/N8 use: a renamed Intrinsics.checkNotNullParameter, a
# call their arguments make, a shared static final value, and a reader of r8/N8's array.

.field public static final K:Ljava/lang/Integer;

.method static constructor <clinit>()V
    .registers 1
    const/16 v0, 0x309
    invoke-static {v0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;
    move-result-object v0
    sput-object v0, Lr8/NC;->K:Ljava/lang/Integer;
    return-void
.end method

.method public static a(Ljava/lang/Object;Ljava/lang/String;)V
    .registers 3
    if-nez p0, :ok
    new-instance v0, Ljava/lang/NullPointerException;
    invoke-direct {v0, p1}, Ljava/lang/NullPointerException;-><init>(Ljava/lang/String;)V
    throw v0
    :ok
    return-void
.end method

.method public static v(I)Ljava/lang/String;
    .registers 2
    invoke-static {p0}, Ljava/lang/String;->valueOf(I)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static at(I)Lr8/N8;
    .registers 2
    sget-object v0, Lr8/N8;->l:[Lr8/N8;
    aget-object v0, v0, p0
    return-object v0
.end method
