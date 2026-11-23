.class public final Li0;
.super Ljava/lang/Object;
.source "r8-map-id-0c249c5cb9f8ab57c4a7d70220ea087446005bd4f68c230235eff18a078d4a9e"

# interfaces
.implements Ls0;


# instance fields
.field public a:Ljava/lang/Number;

.field public final b:Ljava/lang/StringBuilder;


# direct methods
.method public constructor <init>()V
    .registers 3

    .line 1
    const-wide/high16 v0, 0x3ff8000000000000L    # 1.5

    .line 2
    .line 3
    invoke-static {v0, v1}, Ljava/lang/Double;->valueOf(D)Ljava/lang/Double;

    .line 4
    .line 5
    .line 6
    move-result-object v0

    .line 7
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 8
    .line 9
    .line 10
    iput-object v0, p0, Li0;->a:Ljava/lang/Number;

    .line 11
    .line 12
    new-instance v0, Ljava/lang/StringBuilder;

    .line 13
    .line 14
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V

    .line 15
    .line 16
    .line 17
    iput-object v0, p0, Li0;->b:Ljava/lang/StringBuilder;

    .line 18
    .line 19
    return-void
.end method


# virtual methods
.method public final a(Lg0;)Ljava/lang/Object;
    .registers 4

    .line 1
    invoke-virtual {p1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 2
    .line 3
    .line 4
    const-string v0, "get:"

    .line 5
    .line 6
    iget-object v1, p0, Li0;->b:Ljava/lang/StringBuilder;

    .line 7
    .line 8
    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 9
    .line 10
    .line 11
    check-cast p1, Lr0;

    .line 12
    .line 13
    iget-object p1, p1, Lr0;->c:Ljava/lang/String;

    .line 14
    .line 15
    invoke-virtual {v1, p1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 16
    .line 17
    .line 18
    const/16 p1, 0x3b

    .line 19
    .line 20
    invoke-virtual {v1, p1}, Ljava/lang/StringBuilder;->append(C)Ljava/lang/StringBuilder;

    .line 21
    .line 22
    .line 23
    iget-object p0, p0, Li0;->a:Ljava/lang/Number;

    .line 24
    .line 25
    return-object p0
.end method
