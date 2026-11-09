# The enum nested in t/Eh; its constants x and z are instances of t/Ev1 and t/Ev2 created
# as ONE and TWO.
.class public abstract enum Lt/Eh$Ev;
.super Ljava/lang/Enum;
.source "SourceFile"

.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lt/Eh;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x4409
    name = "Ev"
.end annotation

.field public static final enum x:Lt/Eh$Ev;
.field public static final enum z:Lt/Eh$Ev;
.field private static final synthetic y:[Lt/Eh$Ev;

.method static constructor <clinit>()V
    .registers 4
    new-instance v0, Lt/Ev1;
    invoke-direct {v0}, Lt/Ev1;-><init>()V
    sput-object v0, Lt/Eh$Ev;->x:Lt/Eh$Ev;
    new-instance v3, Lt/Ev2;
    invoke-direct {v3}, Lt/Ev2;-><init>()V
    sput-object v3, Lt/Eh$Ev;->z:Lt/Eh$Ev;
    const/4 v1, 0x2
    new-array v1, v1, [Lt/Eh$Ev;
    const/4 v2, 0x0
    aput-object v0, v1, v2
    const/4 v2, 0x1
    aput-object v3, v1, v2
    sput-object v1, Lt/Eh$Ev;->y:[Lt/Eh$Ev;
    return-void
.end method

.method public constructor <init>(Ljava/lang/String;I)V
    .registers 3
    invoke-direct {p0, p1, p2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V
    return-void
.end method

.method public abstract k()I
.end method
