.class public final enum Lz0;
.super Ljava/lang/Enum;
.source "r8-map-id-c5c0cd684d31c58582637553854fee8d2dc6b37f0cd3ff992e105af1656452fd"


# static fields
.field public static final enum a:Lz0;

.field public static final enum b:Lz0;

.field public static final enum c:Lz0;

.field public static final synthetic d:Lt;


# direct methods
.method static constructor <clinit>()V
    .registers 5

    .line 1
    new-instance v0, Lz0;

    .line 2
    .line 3
    const-string v1, "ADD"

    .line 4
    .line 5
    const/4 v2, 0x0

    .line 6
    invoke-direct {v0, v1, v2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V

    .line 7
    .line 8
    .line 9
    sput-object v0, Lz0;->a:Lz0;

    .line 10
    .line 11
    new-instance v1, Lz0;

    .line 12
    .line 13
    const-string v2, "MUL"

    .line 14
    .line 15
    const/4 v3, 0x1

    .line 16
    invoke-direct {v1, v2, v3}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V

    .line 17
    .line 18
    .line 19
    sput-object v1, Lz0;->b:Lz0;

    .line 20
    .line 21
    new-instance v2, Lz0;

    .line 22
    .line 23
    const-string v3, "SUB"

    .line 24
    .line 25
    const/4 v4, 0x2

    .line 26
    invoke-direct {v2, v3, v4}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V

    .line 27
    .line 28
    .line 29
    sput-object v2, Lz0;->c:Lz0;

    .line 30
    .line 31
    filled-new-array {v0, v1, v2}, [Lz0;

    .line 32
    .line 33
    .line 34
    move-result-object v0

    .line 35
    new-instance v1, Lt;

    .line 36
    .line 37
    invoke-direct {v1, v0}, Lt;-><init>([Ljava/lang/Enum;)V

    .line 38
    .line 39
    .line 40
    sput-object v1, Lz0;->d:Lt;

    .line 41
    .line 42
    return-void
.end method
