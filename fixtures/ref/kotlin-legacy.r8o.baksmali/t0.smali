.class public final synthetic Lt0;
.super Lp0;
.source "r8-map-id-e90d6969d3b539c77dbef0dd842e253656752e8a47684e97002b1f26965020cf"

# interfaces
.implements Le0;


# static fields
.field public static final g:Lt0;


# direct methods
.method static constructor <clinit>()V
    .registers 5

    .line 1
    new-instance v0, Lt0;

    .line 2
    .line 3
    const-string v1, "<init>(I)V"

    .line 4
    .line 5
    const/4 v2, 0x0

    .line 6
    const-class v3, Lh1;

    .line 7
    .line 8
    const-string v4, "<init>"

    .line 9
    .line 10
    invoke-direct {v0, v3, v4, v1, v2}, Lp0;-><init>(Ljava/lang/Class;Ljava/lang/String;Ljava/lang/String;I)V

    .line 11
    .line 12
    .line 13
    sput-object v0, Lt0;->g:Lt0;

    .line 14
    .line 15
    return-void
.end method


# virtual methods
.method public final a(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 2

    .line 1
    check-cast p1, Ljava/lang/Number;

    .line 2
    .line 3
    invoke-virtual {p1}, Ljava/lang/Number;->intValue()I

    .line 4
    .line 5
    .line 6
    move-result p0

    .line 7
    new-instance p1, Lh1;

    .line 8
    .line 9
    invoke-direct {p1, p0}, Lh1;-><init>(I)V

    .line 10
    .line 11
    .line 12
    return-object p1
.end method
