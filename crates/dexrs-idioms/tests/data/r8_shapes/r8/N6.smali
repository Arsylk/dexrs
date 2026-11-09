.class public final enum Lr8/N6;
.super Ljava/lang/Enum;

# The $ENTRIES call with its result discarded (R8 removed the unread field; mobywatel con.h3).

.field public static final enum ONE:Lr8/N6;
.field private static final synthetic a:[Lr8/N6;

.method static constructor <clinit>()V
    .registers 3
    new-instance v0, Lr8/N6;
    const-string v1, "ONE"
    const/4 v2, 0x0
    invoke-direct {v0, v1, v2}, Lr8/N6;-><init>(Ljava/lang/String;I)V
    sput-object v0, Lr8/N6;->ONE:Lr8/N6;
    invoke-static {}, Lr8/N6;->c()[Lr8/N6;
    move-result-object v0
    sput-object v0, Lr8/N6;->a:[Lr8/N6;
    invoke-static {v0}, Lr8/EE;->a([Ljava/lang/Enum;)Lr8/EL;
    return-void
.end method

.method private constructor <init>(Ljava/lang/String;I)V
    .registers 3
    invoke-direct {p0, p1, p2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V
    return-void
.end method

.method private static final synthetic c()[Lr8/N6;
    .registers 1
    sget-object v0, Lr8/N6;->ONE:Lr8/N6;
    filled-new-array {v0}, [Lr8/N6;
    move-result-object v0
    return-object v0
.end method
