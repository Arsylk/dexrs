.class public final enum Lr8/E11;
.super Ljava/lang/Enum;

.field public static final enum OFF:Lr8/E11;

.field public static final enum ON:Lr8/E11;

.field private static final synthetic $VALUES:[Lr8/E11;

.method static constructor <clinit>()V
    .registers 4
    const/4 v0, 0x2
    new-array v0, v0, [Lr8/E11;
    new-instance v1, Lr8/E11;
    const-string v2, "OFF"
    const/4 v3, 0x0
    invoke-direct {v1, v2, v3}, Lr8/E11;-><init>(Ljava/lang/String;I)V
    sput-object v1, Lr8/E11;->OFF:Lr8/E11;
    aput-object v1, v0, v3
    new-instance v1, Lr8/E11;
    const-string v2, "ON"
    const/4 v3, 0x1
    invoke-direct {v1, v2, v3}, Lr8/E11;-><init>(Ljava/lang/String;I)V
    sput-object v1, Lr8/E11;->ON:Lr8/E11;
    aput-object v1, v0, v3
    sput-object v0, Lr8/E11;->$VALUES:[Lr8/E11;
    return-void
.end method

.method private constructor <init>(Ljava/lang/String;I)V
    .registers 3
    invoke-direct {p0, p1, p2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V
    return-void
.end method
