.class public final enum Lr8/E15;
.super Ljava/lang/Enum;

.field public static final enum ONE:Lr8/E15;

.field private static final synthetic $VALUES:[Lr8/E15;

.field private final id:Ljava/lang/String;

.method static constructor <clinit>()V
    .registers 5
    new-instance v0, Lr8/E15;
    const-string v1, "ONE"
    const/4 v2, 0x0
    const-string v3, "one"
    invoke-direct {v0, v1, v2, v3}, Lr8/E15;-><init>(Ljava/lang/String;ILjava/lang/String;)V
    sput-object v0, Lr8/E15;->ONE:Lr8/E15;
    const/4 v1, 0x1
    new-array v1, v1, [Lr8/E15;
    aput-object v0, v1, v2
    sput-object v1, Lr8/E15;->$VALUES:[Lr8/E15;
    return-void
.end method

.method private constructor <init>(Ljava/lang/String;ILjava/lang/String;)V
    .registers 5
    const-string v0, "id"
    invoke-static {p3, v0}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V
    invoke-direct {p0, p1, p2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V
    iput-object p3, p0, Lr8/E15;->id:Ljava/lang/String;
    return-void
.end method
