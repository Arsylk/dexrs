.class public abstract Lq;
.super Ljava/lang/Object;
.source "r8-map-id-a9a5ca0d9e675b4893ba0cbd2c2870bdc0dede3997ec1b6eee6edff088e76bf9"


# static fields
.field public static final a:Ljava/util/List;

.field public static final b:Z


# direct methods
.method static constructor <clinit>()V
    .registers 2

    .line 1
    const-string v0, "x"

    .line 2
    .line 3
    const-string v1, "y"

    .line 4
    .line 5
    filled-new-array {v0, v1}, [Ljava/lang/String;

    .line 6
    .line 7
    .line 8
    move-result-object v0

    .line 9
    invoke-static {v0}, Lc;->b([Ljava/lang/Object;)Ljava/util/List;

    .line 10
    .line 11
    .line 12
    move-result-object v0

    .line 13
    sput-object v0, Lq;->a:Ljava/util/List;

    .line 14
    .line 15
    const/4 v0, 0x1

    .line 16
    sput-boolean v0, Lq;->b:Z

    .line 17
    .line 18
    return-void
.end method
