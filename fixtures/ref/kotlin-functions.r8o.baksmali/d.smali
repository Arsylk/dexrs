.class public final synthetic Ld;
.super Ljava/lang/Object;
.source "r8-map-id-87a177695b239e717113c60092777ab652424b144a5d582e822349ce41136ae4"

# interfaces
.implements Lb;


# instance fields
.field public final synthetic a:Lb;

.field public final synthetic b:Lb;


# direct methods
.method public synthetic constructor <init>(Lb;Lb;)V
    .registers 3

    .line 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 2
    .line 3
    .line 4
    iput-object p1, p0, Ld;->a:Lb;

    .line 5
    .line 6
    iput-object p2, p0, Ld;->b:Lb;

    .line 7
    .line 8
    return-void
.end method


# virtual methods
.method public final a(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 3

    .line 1
    check-cast p1, Ljava/lang/Integer;

    .line 2
    .line 3
    invoke-virtual {p1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 4
    .line 5
    .line 6
    iget-object v0, p0, Ld;->b:Lb;

    .line 7
    .line 8
    invoke-interface {v0, p1}, Lb;->a(Ljava/lang/Object;)Ljava/lang/Object;

    .line 9
    .line 10
    .line 11
    move-result-object p1

    .line 12
    iget-object p0, p0, Ld;->a:Lb;

    .line 13
    .line 14
    invoke-interface {p0, p1}, Lb;->a(Ljava/lang/Object;)Ljava/lang/Object;

    .line 15
    .line 16
    .line 17
    move-result-object p0

    .line 18
    check-cast p0, Ljava/lang/Number;

    .line 19
    .line 20
    invoke-virtual {p0}, Ljava/lang/Number;->intValue()I

    .line 21
    .line 22
    .line 23
    move-result p0

    .line 24
    invoke-static {p0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    .line 25
    .line 26
    .line 27
    move-result-object p0

    .line 28
    return-object p0
.end method
