.class public final enum Le;
.super Ljava/lang/Enum;
.source "r8-map-id-3a9608421780c6214a00d293461f042fc8e04e74ab211a8b734684faa6908310"


# static fields
.field public static final enum a:Le;

.field public static final enum b:Le;

.field public static final enum c:Le;


# direct methods
.method static constructor <clinit>()V
    .registers 3

    .line 1
    new-instance v0, Le;

    .line 2
    .line 3
    const-string v1, "COROUTINE_SUSPENDED"

    .line 4
    .line 5
    const/4 v2, 0x0

    .line 6
    invoke-direct {v0, v1, v2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V

    .line 7
    .line 8
    .line 9
    sput-object v0, Le;->a:Le;

    .line 10
    .line 11
    new-instance v0, Le;

    .line 12
    .line 13
    const-string v1, "UNDECIDED"

    .line 14
    .line 15
    const/4 v2, 0x1

    .line 16
    invoke-direct {v0, v1, v2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V

    .line 17
    .line 18
    .line 19
    sput-object v0, Le;->b:Le;

    .line 20
    .line 21
    new-instance v0, Le;

    .line 22
    .line 23
    const-string v1, "RESUMED"

    .line 24
    .line 25
    const/4 v2, 0x2

    .line 26
    invoke-direct {v0, v1, v2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V

    .line 27
    .line 28
    .line 29
    sput-object v0, Le;->c:Le;

    .line 30
    .line 31
    return-void
.end method
