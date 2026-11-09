.class public final enum Lr8/KDE;
.super Ljava/lang/Enum;

# mobywatel ct.a: a Kotlin enum whose constants default their arguments through the
# synthetic $default constructor (mask and marker), which only R8 left in place.
.annotation system Ldalvik/annotation/Signature;
    value = {
        "Ljava/lang/Enum<",
        "Lr8/KDE;",
        ">;"
    }
.end annotation
.field public static final enum c:Lr8/KDE;
.field public static final enum d:Lr8/KDE;
.field public static final enum e:Lr8/KDE;
.field private static final synthetic f:[Lr8/KDE;
.field private final a:Z
.field private final b:Z
.method static constructor <clinit>()V
    .registers 8
    new-instance v0, Lr8/KDE;
    const/4 v5, 0x3
    const/4 v6, 0x0
    const-string v1, "NO_ARGUMENTS"
    const/4 v2, 0x0
    const/4 v3, 0x0
    const/4 v4, 0x0
    invoke-direct/range {v0 .. v6}, Lr8/KDE;-><init>(Ljava/lang/String;IZZILr8/KDM;)V
    sput-object v0, Lr8/KDE;->c:Lr8/KDE;
    new-instance v1, Lr8/KDE;
    const/4 v6, 0x2
    const/4 v7, 0x0
    const-string v2, "UNLESS_EMPTY"
    const/4 v3, 0x1
    const/4 v4, 0x1
    const/4 v5, 0x0
    invoke-direct/range {v1 .. v7}, Lr8/KDE;-><init>(Ljava/lang/String;IZZILr8/KDM;)V
    sput-object v1, Lr8/KDE;->d:Lr8/KDE;
    new-instance v0, Lr8/KDE;
    const/4 v1, 0x2
    const/4 v2, 0x1
    const-string v3, "ALWAYS_PARENTHESIZED"
    invoke-direct {v0, v3, v1, v2, v2}, Lr8/KDE;-><init>(Ljava/lang/String;IZZ)V
    sput-object v0, Lr8/KDE;->e:Lr8/KDE;
    invoke-static {}, Lr8/KDE;->b()[Lr8/KDE;
    move-result-object v0
    sput-object v0, Lr8/KDE;->f:[Lr8/KDE;
    return-void
.end method
.method private constructor <init>(Ljava/lang/String;IZZ)V
    .registers 5
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(ZZ)V"
        }
    .end annotation
    invoke-direct {p0, p1, p2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V
    iput-boolean p3, p0, Lr8/KDE;->a:Z
    iput-boolean p4, p0, Lr8/KDE;->b:Z
    return-void
.end method
.method synthetic constructor <init>(Ljava/lang/String;IZZILr8/KDM;)V
    .registers 8
    and-int/lit8 p6, p5, 0x1
    const/4 v0, 0x0
    if-eqz p6, :cond_6
    move p3, v0
    :cond_6
    and-int/lit8 p5, p5, 0x2
    if-eqz p5, :cond_b
    move p4, v0
    :cond_b
    invoke-direct {p0, p1, p2, p3, p4}, Lr8/KDE;-><init>(Ljava/lang/String;IZZ)V
    return-void
.end method
.method private static final synthetic b()[Lr8/KDE;
    .registers 3
    sget-object v0, Lr8/KDE;->c:Lr8/KDE;
    sget-object v1, Lr8/KDE;->d:Lr8/KDE;
    sget-object v2, Lr8/KDE;->e:Lr8/KDE;
    filled-new-array {v0, v1, v2}, [Lr8/KDE;
    move-result-object v0
    return-object v0
.end method
.method public static valueOf(Ljava/lang/String;)Lr8/KDE;
    .registers 2
    const-class v0, Lr8/KDE;
    invoke-static {v0, p0}, Ljava/lang/Enum;->valueOf(Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/Enum;
    move-result-object p0
    check-cast p0, Lr8/KDE;
    return-object p0
.end method
.method public static values()[Lr8/KDE;
    .registers 1
    sget-object v0, Lr8/KDE;->f:[Lr8/KDE;
    invoke-virtual {v0}, Ljava/lang/Object;->clone()Ljava/lang/Object;
    move-result-object v0
    check-cast v0, [Lr8/KDE;
    return-object v0
.end method
.method public final e()Z
    .registers 2
    iget-boolean v0, p0, Lr8/KDE;->a:Z
    return v0
.end method
.method public final g()Z
    .registers 2
    iget-boolean v0, p0, Lr8/KDE;->b:Z
    return v0
.end method
