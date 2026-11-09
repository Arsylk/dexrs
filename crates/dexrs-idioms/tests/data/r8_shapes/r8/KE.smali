.class public abstract enum Lr8/KE;
.super Ljava/lang/Enum;

# A Kotlin enum whose constants have bodies: kotlinc's named entry classes (KE$a, KE$b,
# InnerClass "a"/"b", static final, without ACC_ENUM; mobywatel a60.a).

.annotation system Ldalvik/annotation/MemberClasses;
    value = {
        Lr8/KE$a;,
        Lr8/KE$b;
    }
.end annotation

.field public static final enum ONE:Lr8/KE;
.field public static final enum TWO:Lr8/KE;
.field private static final synthetic a:[Lr8/KE;

.method static constructor <clinit>()V
    .registers 4
    new-instance v0, Lr8/KE$a;
    const-string v1, "ONE"
    const/4 v2, 0x0
    invoke-direct {v0, v1, v2}, Lr8/KE$a;-><init>(Ljava/lang/String;I)V
    sput-object v0, Lr8/KE;->ONE:Lr8/KE;
    new-instance v0, Lr8/KE$b;
    const-string v1, "TWO"
    const/4 v2, 0x1
    invoke-direct {v0, v1, v2}, Lr8/KE$b;-><init>(Ljava/lang/String;I)V
    sput-object v0, Lr8/KE;->TWO:Lr8/KE;
    invoke-static {}, Lr8/KE;->b()[Lr8/KE;
    move-result-object v0
    sput-object v0, Lr8/KE;->a:[Lr8/KE;
    return-void
.end method

.method private constructor <init>(Ljava/lang/String;I)V
    .registers 3
    invoke-direct {p0, p1, p2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V
    return-void
.end method

.method public synthetic constructor <init>(Ljava/lang/String;ILr8/KDM;)V
    .registers 4
    invoke-direct {p0, p1, p2}, Lr8/KE;-><init>(Ljava/lang/String;I)V
    return-void
.end method

.method private static final synthetic b()[Lr8/KE;
    .registers 2
    sget-object v0, Lr8/KE;->ONE:Lr8/KE;
    sget-object v1, Lr8/KE;->TWO:Lr8/KE;
    filled-new-array {v0, v1}, [Lr8/KE;
    move-result-object v0
    return-object v0
.end method

.method public abstract f()I
.end method
