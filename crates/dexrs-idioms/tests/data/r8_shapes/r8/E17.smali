.class public final enum Lr8/E17;
.super Ljava/lang/Enum;

.field public static final enum ONE:Lr8/E17;

.field private static final synthetic $VALUES:[Lr8/E17;

.field public final A00:I

.method static constructor <clinit>()V
    .registers 5
    new-instance v0, Lr8/E17;
    const/4 v1, 0x0
    const/4 v2, 0x7
    const-string v3, "ONE"
    invoke-direct {v0, v1, v2, v3}, Lr8/E17;-><init>(IILjava/lang/String;)V
    sput-object v0, Lr8/E17;->ONE:Lr8/E17;
    const/4 v2, 0x1
    new-array v2, v2, [Lr8/E17;
    aput-object v0, v2, v1
    sput-object v2, Lr8/E17;->$VALUES:[Lr8/E17;
    return-void
.end method

.method private constructor <init>(IILjava/lang/String;)V
    .registers 4
    invoke-direct {p0, p3, p1}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V
    iput p1, p0, Lr8/E17;->A00:I
    return-void
.end method
