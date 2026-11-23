.class public final synthetic Lg;
.super Ljava/lang/Object;
.source "r8-map-id-c4d60f26520866b37b91e3270d481a2b15d8980dfff36c46c5cd415ccf3c52bd"

# interfaces
.implements Ld;


# instance fields
.field public final synthetic a:Lo;


# direct methods
.method public synthetic constructor <init>(Lo;)V
    .registers 2

    .line 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 2
    .line 3
    .line 4
    iput-object p1, p0, Lg;->a:Lo;

    .line 5
    .line 6
    return-void
.end method


# virtual methods
.method public final a()Ljava/lang/Object;
    .registers 2

    .line 1
    iget-object p0, p0, Lg;->a:Lo;

    .line 2
    .line 3
    iget v0, p0, Lo;->a:I

    .line 4
    .line 5
    add-int/lit8 v0, v0, 0x1

    .line 6
    .line 7
    iput v0, p0, Lo;->a:I

    .line 8
    .line 9
    invoke-static {v0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    .line 10
    .line 11
    .line 12
    move-result-object p0

    .line 13
    return-object p0
.end method
