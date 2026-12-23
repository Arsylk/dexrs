.class public final enum Lr8/N4;
.super Ljava/lang/Enum;

# kotlinc's $ENTRIES shape as d8 leaves it without R8 (the array field read back and cast),
# names kept, through the stand-in r8/EK.enumEntries.

.field public static final enum ONE:Lr8/N4;
.field public static final enum TWO:Lr8/N4;
.field private static final synthetic $VALUES:[Lr8/N4;
.field private static final synthetic $ENTRIES:Lr8/EKL;

.method static constructor <clinit>()V
    .registers 3
    new-instance v0, Lr8/N4;
    const-string v1, "ONE"
    const/4 v2, 0x0
    invoke-direct {v0, v1, v2}, Lr8/N4;-><init>(Ljava/lang/String;I)V
    sput-object v0, Lr8/N4;->ONE:Lr8/N4;
    new-instance v0, Lr8/N4;
    const-string v1, "TWO"
    const/4 v2, 0x1
    invoke-direct {v0, v1, v2}, Lr8/N4;-><init>(Ljava/lang/String;I)V
    sput-object v0, Lr8/N4;->TWO:Lr8/N4;
    invoke-static {}, Lr8/N4;->$values()[Lr8/N4;
    move-result-object v0
    sput-object v0, Lr8/N4;->$VALUES:[Lr8/N4;
    sget-object v0, Lr8/N4;->$VALUES:[Lr8/N4;
    check-cast v0, [Ljava/lang/Enum;
    invoke-static {v0}, Lr8/EK;->enumEntries([Ljava/lang/Enum;)Lr8/EKL;
    move-result-object v0
    sput-object v0, Lr8/N4;->$ENTRIES:Lr8/EKL;
    return-void
.end method

.method private constructor <init>(Ljava/lang/String;I)V
    .registers 3
    invoke-direct {p0, p1, p2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V
    return-void
.end method

.method private static final synthetic $values()[Lr8/N4;
    .registers 2
    sget-object v0, Lr8/N4;->ONE:Lr8/N4;
    sget-object v1, Lr8/N4;->TWO:Lr8/N4;
    filled-new-array {v0, v1}, [Lr8/N4;
    move-result-object v0
    return-object v0
.end method

.method public static values()[Lr8/N4;
    .registers 1
    sget-object v0, Lr8/N4;->$VALUES:[Lr8/N4;
    invoke-virtual {v0}, Ljava/lang/Object;->clone()Ljava/lang/Object;
    move-result-object v0
    check-cast v0, [Lr8/N4;
    return-object v0
.end method

.method public static getEntries()Lr8/EKL;
    .registers 1
    sget-object v0, Lr8/N4;->$ENTRIES:Lr8/EKL;
    return-object v0
.end method
