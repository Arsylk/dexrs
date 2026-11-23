.class public final synthetic Lu0;
.super Lp0;
.source "r8-map-id-e90d6969d3b539c77dbef0dd842e253656752e8a47684e97002b1f26965020cf"

# interfaces
.implements Le0;


# static fields
.field public static final g:Lu0;


# direct methods
.method static constructor <clinit>()V
    .registers 5

    .line 1
    new-instance v0, Lu0;

    .line 2
    .line 3
    const-string v1, "twice(I)I"

    .line 4
    .line 5
    const/4 v2, 0x1

    .line 6
    const-class v3, Lfx/kotlin/legacy/LegacyKt;

    .line 7
    .line 8
    const-string v4, "twice"

    .line 9
    .line 10
    invoke-direct {v0, v3, v4, v1, v2}, Lp0;-><init>(Ljava/lang/Class;Ljava/lang/String;Ljava/lang/String;I)V

    .line 11
    .line 12
    .line 13
    sput-object v0, Lu0;->g:Lu0;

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
    invoke-static {p0}, Lfx/kotlin/legacy/LegacyKt;->twice(I)I

    .line 8
    .line 9
    .line 10
    move-result p0

    .line 11
    invoke-static {p0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    .line 12
    .line 13
    .line 14
    move-result-object p0

    .line 15
    return-object p0
.end method
