.class public final Lb1;
.super Ljava/lang/Object;
.source "r8-map-id-b26b19b476e95be215f0c9f7b2777af314c81f144691c3a22101da79eef04d74"

# interfaces
.implements Li;


# static fields
.field public static final a:Lh;


# direct methods
.method static constructor <clinit>()V
    .registers 2

    .line 1
    new-instance v0, Lh;

    .line 2
    .line 3
    const/4 v1, 0x2

    .line 4
    invoke-direct {v0, v1}, Lh;-><init>(B)V

    .line 5
    .line 6
    .line 7
    sput-object v0, Lb1;->a:Lh;

    .line 8
    .line 9
    return-void
.end method


# virtual methods
.method public final a(Lh;)Lb1;
    .registers 3

    .line 1
    sget-object v0, Lb1;->a:Lh;

    .line 2
    .line 3
    if-eq v0, p1, :cond_0

    .line 4
    .line 5
    const/4 p0, 0x0

    .line 6
    :cond_0
    return-object p0
.end method
